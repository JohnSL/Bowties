//! Memory Configuration Protocol implementation
//!
//! Implements the OpenLCB Memory Configuration Protocol for reading and writing
//! configuration data and CDI from nodes.

use crate::protocol::frame::GridConnectFrame;
use crate::types::NodeID;
use crate::{Error, Result};

/// Memory address space identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressSpace {
    /// ACDI manufacturer-defined space (0xFC)
    AcdiManufacturer,
    /// ACDI user-defined space (0xFB) - holds User Name and User Description
    AcdiUser,
    /// Configuration space (0xFD)
    Configuration,
    /// All memory space (0xFE)
    AllMemory,
    /// CDI space (0xFF) - Configuration Description Information
    Cdi,
    /// Any other address space (0x00–0xFA) — vendor-specific, traction, etc.
    Other(u8),
}

impl AddressSpace {
    /// Get the space byte value
    pub fn value(&self) -> u8 {
        match self {
            AddressSpace::AcdiUser => 0xFB,
            AddressSpace::AcdiManufacturer => 0xFC,
            AddressSpace::Configuration => 0xFD,
            AddressSpace::AllMemory => 0xFE,
            AddressSpace::Cdi => 0xFF,
            AddressSpace::Other(v) => *v,
        }
    }

    /// Convert a raw u8 space byte to an AddressSpace enum variant.
    pub fn from_u8(byte: u8) -> std::result::Result<Self, String> {
        Ok(match byte {
            0xFB => AddressSpace::AcdiUser,
            0xFC => AddressSpace::AcdiManufacturer,
            0xFD => AddressSpace::Configuration,
            0xFE => AddressSpace::AllMemory,
            0xFF => AddressSpace::Cdi,
            other => AddressSpace::Other(other),
        })
    }

    /// Get the command flag for this space (without space byte).
    /// Spaces >= 0xFD use embedded format (low 2 bits encode the space).
    /// Spaces < 0xFD use generic format (0x40 + separate space byte).
    pub fn command_flag(&self) -> u8 {
        match self {
            AddressSpace::AcdiUser => 0x40,
            AddressSpace::AcdiManufacturer => 0x40,
            AddressSpace::Configuration => 0x41,
            AddressSpace::AllMemory => 0x42,
            AddressSpace::Cdi => 0x43,
            AddressSpace::Other(_) => 0x40, // generic format
        }
    }
}

/// Memory configuration command builder
pub struct MemoryConfigCmd;

impl MemoryConfigCmd {
    /// Build a read command datagram
    ///
    /// Uses embedded format (`0x41`/`0x42`/`0x43`) for spaces `>= 0xFD`
    /// (Configuration/AllMemory/CDI), omitting the separate space byte → 7-byte payload.
    /// Uses generic format (`0x40` + space byte) for `AcdiUser`/`AcdiManufacturer`
    /// → 8-byte payload.  Mirrors `MemoryConfigurationService.fillRequest()` in OpenLCB_Java.
    ///
    /// # Arguments
    /// * `source_alias` - Our node alias
    /// * `dest_alias` - Target node alias
    /// * `space` - Address space to read from
    /// * `address` - Starting address (32-bit)
    /// * `count` - Number of bytes to read (1-64)
    ///
    /// # Returns
    /// Vector of GridConnect frames to send (may be single or multi-frame)
    pub fn build_read(
        source_alias: u16,
        dest_alias: u16,
        space: AddressSpace,
        address: u32,
        count: u8,
    ) -> Result<Vec<GridConnectFrame>> {
        if count == 0 || count > 64 {
            return Err(Error::Protocol(format!(
                "Invalid read count: {} (must be 1-64)",
                count
            )));
        }

        let mut data = Vec::new();
        data.push(0x20); // Memory Configuration command byte

        // Embedded format for spaces >= 0xFD (space encoded in low 2 bits of command);
        // generic format for lower spaces (separate space byte follows address).
        let cmd = space.command_flag();
        data.push(cmd);

        // Address (big-endian, 32-bit)
        data.extend_from_slice(&address.to_be_bytes());

        // Generic format only: include the separate address-space byte
        if cmd == 0x40 {
            data.push(space.value());
        }

        // Count
        data.push(count);

        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// Parse a read reply datagram.
    ///
    /// Canonical rule from `OpenLCB_Java MemoryConfigurationService.getPayloadOffset(data)`:
    /// - `reply[1] & 0x03 != 0` → **embedded** reply (`0x51`/`0x52`/`0x53`/`0x59`–`0x5B`):
    ///   space encoded in low bits of command, **no** separate space byte, payload at `[6..]`.
    /// - `reply[1] & 0x03 == 0` → **generic** reply (`0x50`/`0x58`):
    ///   space byte **always** present at `[6]`, payload at `[7..]`.
    ///
    /// # Arguments
    /// * `data` - Datagram payload
    ///
    /// # Returns
    /// Read reply with success or failure information
    pub fn parse_read_reply(data: &[u8]) -> Result<ReadReply> {
        if data.len() < 6 {
            return Err(Error::Protocol(format!(
                "Read reply too short: {} bytes",
                data.len()
            )));
        }

        if data[0] != 0x20 {
            return Err(Error::Protocol(format!(
                "Invalid memory config command byte: 0x{:02X}",
                data[0]
            )));
        }

        let command = data[1];

        // Must be a read reply command (0x5x)
        if (command & 0xF0) != 0x50 {
            return Err(Error::Protocol(format!(
                "Not a read reply command: 0x{:02X}",
                command
            )));
        }

        // Bit 3 (0x08) indicates failure
        let is_fail = (command & 0x08) != 0;

        // Bits 0-1 non-zero → embedded format; zero → generic format
        let is_embedded = (command & 0x03) != 0;

        // Address (big-endian, 32-bit)
        let address = u32::from_be_bytes([data[2], data[3], data[4], data[5]]);

        if is_embedded {
            // Embedded: space = 0xFC + (bits 0-1); no space byte; payload/error at [6..]
            let space = match command & 0x03 {
                0x01 => AddressSpace::Configuration,
                0x02 => AddressSpace::AllMemory,
                0x03 => AddressSpace::Cdi,
                _ => unreachable!(),
            };

            if is_fail {
                if data.len() < 8 {
                    return Err(Error::Protocol("Missing error code in failed embedded reply".into()));
                }
                let error_code = u16::from_be_bytes([data[6], data[7]]);
                let message = if data.len() > 8 {
                    String::from_utf8_lossy(&data[8..])
                        .trim_end_matches('\0')
                        .to_string()
                } else {
                    String::new()
                };
                Ok(ReadReply::Failed { address, space, error_code, message })
            } else {
                Ok(ReadReply::Success { address, space, data: data[6..].to_vec() })
            }
        } else {
            // Generic: space byte ALWAYS at [6], payload/error at [7..]
            if data.len() < 7 {
                return Err(Error::Protocol("Generic format reply too short".into()));
            }
            let space = match data[6] {
                0xFB => AddressSpace::AcdiUser,
                0xFC => AddressSpace::AcdiManufacturer,
                0xFD => AddressSpace::Configuration,
                0xFE => AddressSpace::AllMemory,
                0xFF => AddressSpace::Cdi,
                b => AddressSpace::Other(b),
            };

            if is_fail {
                if data.len() < 9 {
                    return Err(Error::Protocol("Missing error code in failed generic reply".into()));
                }
                let error_code = u16::from_be_bytes([data[7], data[8]]);
                let message = if data.len() > 9 {
                    String::from_utf8_lossy(&data[9..])
                        .trim_end_matches('\0')
                        .to_string()
                } else {
                    String::new()
                };
                Ok(ReadReply::Failed { address, space, error_code, message })
            } else {
                Ok(ReadReply::Success { address, space, data: data[7..].to_vec() })
            }
        }
    }

    /// Match a datagram against the read of `space` at `address`.
    ///
    /// Identity is decided before outcome: a success or failure is reported
    /// only for a reply that names the requested space and address. As in
    /// JMRI `MemoryConfigurationService` (`compareResponse` runs before the
    /// failure bit is examined), anything else is [`ReadReplyMatch::NotOurs`].
    ///
    /// # Errors
    /// The datagram is a read reply but cannot be parsed, so its identity
    /// cannot be established.
    pub fn match_read_reply(
        datagram: &[u8],
        space: u8,
        address: u32,
    ) -> Result<ReadReplyMatch> {
        if !matches!(datagram, [0x20, command, ..] if command & 0xF0 == 0x50) {
            return Ok(ReadReplyMatch::NotOurs);
        }

        let (reply_space, reply_address, outcome) = match Self::parse_read_reply(datagram)? {
            ReadReply::Success { address, space, data } => {
                (space, address, ReadReplyMatch::Success { data })
            }
            ReadReply::Failed { address, space, error_code, message } => {
                (space, address, ReadReplyMatch::Failed { error_code, message })
            }
        };

        if reply_space.value() != space || reply_address != address {
            return Ok(ReadReplyMatch::NotOurs);
        }
        Ok(outcome)
    }

    /// Parse a write reply datagram (S-9.7.4.2 section 4.9).
    ///
    /// ```text
    /// [0x20, 0x10 | 0x18 (failed) | space bits, addr(4 BE),
    ///  space byte (only when the space bits are 0),
    ///  error_code(2 BE, failure only), optional UTF-8 message]
    /// ```
    ///
    /// The low two bits of the command select the space exactly as in
    /// [`Self::parse_read_reply`].
    pub fn parse_write_reply(data: &[u8]) -> Result<WriteReply> {
        if data.len() < 6 {
            return Err(Error::Protocol(format!(
                "Write reply too short: {} bytes",
                data.len()
            )));
        }

        if data[0] != 0x20 {
            return Err(Error::Protocol(format!(
                "Invalid memory config command byte: 0x{:02X}",
                data[0]
            )));
        }

        let command = data[1];

        // Must be a write reply command (0x1x)
        if (command & 0xF0) != 0x10 {
            return Err(Error::Protocol(format!(
                "Not a write reply command: 0x{:02X}",
                command
            )));
        }

        let address = u32::from_be_bytes([data[2], data[3], data[4], data[5]]);

        // Offset of the first byte after the address (and space byte, if any).
        let (space, offset) = match command & 0x03 {
            0x01 => (AddressSpace::Configuration, 6),
            0x02 => (AddressSpace::AllMemory, 6),
            0x03 => (AddressSpace::Cdi, 6),
            _ => {
                if data.len() < 7 {
                    return Err(Error::Protocol("Generic format write reply too short".into()));
                }
                let space = match data[6] {
                    0xFB => AddressSpace::AcdiUser,
                    0xFC => AddressSpace::AcdiManufacturer,
                    0xFD => AddressSpace::Configuration,
                    0xFE => AddressSpace::AllMemory,
                    0xFF => AddressSpace::Cdi,
                    b => AddressSpace::Other(b),
                };
                (space, 7)
            }
        };

        // Bit 3 (0x08) indicates failure
        if (command & 0x08) == 0 {
            return Ok(WriteReply::Success { address, space });
        }

        if data.len() < offset + 2 {
            return Err(Error::Protocol("Missing error code in failed write reply".into()));
        }
        let error_code = u16::from_be_bytes([data[offset], data[offset + 1]]);
        let message = String::from_utf8_lossy(&data[offset + 2..])
            .trim_end_matches('\0')
            .to_string();
        Ok(WriteReply::Failed { address, space, error_code, message })
    }

    /// Build a write command datagram.
    ///
    /// Mirrors `build_read()` but uses write command bytes (0x00-0x03 instead of 0x40-0x43)
    /// and includes data payload instead of read count.
    ///
    /// Per OpenLCB_Java `MemoryConfigurationService.McsWriteMemo.fillRequest()`.
    ///
    /// # Arguments
    /// * `source_alias` - Our node alias
    /// * `dest_alias` - Target node alias
    /// * `space` - Address space to write to
    /// * `address` - Starting address (32-bit)
    /// * `payload` - Data bytes to write (1-64 bytes)
    ///
    /// # Returns
    /// Vector of GridConnect frames to send
    pub fn build_write(
        source_alias: u16,
        dest_alias: u16,
        space: AddressSpace,
        address: u32,
        payload: &[u8],
    ) -> Result<Vec<GridConnectFrame>> {
        if payload.is_empty() || payload.len() > 64 {
            return Err(Error::Protocol(format!(
                "Invalid write payload size: {} (must be 1-64)",
                payload.len()
            )));
        }

        let mut data = Vec::new();
        data.push(0x20); // Memory Configuration command byte

        // Write command byte: read_cmd - 0x40
        // Embedded format for spaces >= 0xFD; generic format for lower spaces.
        let cmd = space.command_flag() - 0x40;
        data.push(cmd);

        // Address (big-endian, 32-bit)
        data.extend_from_slice(&address.to_be_bytes());

        // Generic format only: include the separate address-space byte
        if cmd == 0x00 {
            data.push(space.value());
        }

        // Data payload
        data.extend_from_slice(payload);

        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// Build an Update Complete command datagram.
    ///
    /// Sends `[0x20, 0xA8]` to signal the node to persist configuration changes.
    /// Per S-9.7.4.2 §4.23.
    ///
    /// # Arguments
    /// * `source_alias` - Our node alias
    /// * `dest_alias` - Target node alias
    ///
    /// # Returns
    /// Vector of GridConnect frames to send
    pub fn build_update_complete(
        source_alias: u16,
        dest_alias: u16,
    ) -> Result<Vec<GridConnectFrame>> {
        let data = vec![0x20, 0xA8];
        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// D21: Build a Get Address Space Information command.
    ///
    /// Sends `[0x20, 0x84, space]` to query info about an address space.
    /// The reply carries the highest address, flags, and optional description.
    pub fn build_get_address_space_info(
        source_alias: u16,
        dest_alias: u16,
        space: AddressSpace,
    ) -> Result<Vec<GridConnectFrame>> {
        let data = vec![0x20, 0x84, space.value()];
        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// D22: Build a Factory Reset command, which erases the node's configuration.
    ///
    /// Sends `[0x20, 0xAA]` and the target's own NodeID, which the node checks
    /// before it resets. OpenMRN: `MemoryConfigDefs::COMMAND_FACTORY_RESET`.
    pub fn build_factory_reset(
        source_alias: u16,
        dest_alias: u16,
        node_id: NodeID,
    ) -> Result<Vec<GridConnectFrame>> {
        let mut data = vec![0x20, 0xAA];
        data.extend_from_slice(node_id.as_bytes());
        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// D22: Build a Reboot command, which keeps the node's configuration.
    ///
    /// Sends `[0x20, 0xA9]`. OpenMRN: `MemoryConfigDefs::COMMAND_RESET`.
    pub fn build_reboot(
        source_alias: u16,
        dest_alias: u16,
    ) -> Result<Vec<GridConnectFrame>> {
        let data = vec![0x20, 0xA9];
        GridConnectFrame::create_datagram_frames(source_alias, dest_alias, data)
    }

    /// Build a MemoryConfigRead SUCCESS reply datagram payload.
    ///
    /// Returns the bytes that a peer would place inside a datagram whose
    /// transport framing is added separately (see
    /// `GridConnectFrame::create_datagram_frames`). Layout matches what
    /// [`Self::parse_read_reply`] consumes:
    ///
    /// ```text
    /// [0x20, reply_cmd, addr(4 BE), space byte (generic format only), payload...]
    /// ```
    ///
    /// where `reply_cmd` is `space.command_flag() + 0x10` — Configuration
    /// (0x41) → 0x51; CDI (0x43) → 0x53; generic spaces (0x40) → 0x50; per
    /// S-9.7.4.4 reply-command encoding (`read_cmd | 0x10`).
    ///
    /// The encoder/decoder pair (`build_read_reply_success` +
    /// `parse_read_reply`) exists per protocol-crate completeness
    /// (`lcc-rs.instructions.md`) — Bowties itself is a memory-config
    /// *client* and has no production emitter of memory-config reply
    /// frames, but the encoder is the single citation seam for the reply
    /// byte order and removes wire-encoding duplication across integration
    /// test fixtures.
    pub fn build_read_reply_success(
        space: AddressSpace,
        address: u32,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut data = Self::read_reply_header(space.command_flag() + 0x10, space, address);
        data.extend_from_slice(payload);
        data
    }

    /// Build a MemoryConfigRead FAILED reply datagram payload.
    ///
    /// A FAILED reply carries a peer-reported read error inside an
    /// otherwise-valid memory-config reply. Layout matches what
    /// [`Self::parse_read_reply`] consumes:
    ///
    /// ```text
    /// [0x20, reply_cmd | 0x08, addr(4 BE), space byte (generic format only),
    ///  error_code(2 BE)]
    /// ```
    ///
    /// where `reply_cmd | 0x08` is the failure flag applied to the same
    /// reply command as [`Self::build_read_reply_success`] — Configuration
    /// FAILED (0x51 | 0x08) → 0x59; CDI FAILED (0x53 | 0x08) → 0x5B; per
    /// S-9.7.4.4.
    ///
    /// Companion of [`Self::build_read_reply_success`]; see that function's
    /// note on why the encoder exists in the protocol crate despite Bowties
    /// having no production emitter.
    pub fn build_read_reply_failed(
        space: AddressSpace,
        address: u32,
        error_code: u16,
    ) -> Vec<u8> {
        let mut data = Self::read_reply_header(space.command_flag() + 0x18, space, address);
        data.extend_from_slice(&error_code.to_be_bytes());
        data
    }

    /// Bytes shared by success and failed read replies: command, address and,
    /// in the generic format only, the address-space byte.
    fn read_reply_header(reply_cmd: u8, space: AddressSpace, address: u32) -> Vec<u8> {
        let mut data = vec![0x20, reply_cmd];
        data.extend_from_slice(&address.to_be_bytes());
        if space.command_flag() == 0x40 {
            data.push(space.value());
        }
        data
    }
}

/// D21: Parsed address space information reply.
#[derive(Debug, Clone)]
pub struct AddressSpaceInfo {
    /// Address space number
    pub space: AddressSpace,
    /// Highest address in this space
    pub highest_address: u32,
    /// Lowest address (0 if not present in reply)
    pub lowest_address: u32,
    /// Whether this space is read-only
    pub read_only: bool,
    /// Optional description string
    pub description: String,
}

impl AddressSpaceInfo {
    /// Parse a Get Address Space Information reply datagram.
    ///
    /// Reply format: `[0x20, 0x87, space, highest(4), flags, [lowest(4)], [description...]]`
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < 8 {
            return Err(crate::Error::Protocol(
                format!("Address Space Info reply too short: {} bytes", data.len()),
            ));
        }
        if data[0] != 0x20 || data[1] != 0x87 {
            return Err(crate::Error::Protocol(
                format!("Not an Address Space Info reply: [{:02X}, {:02X}]", data[0], data[1]),
            ));
        }
        let space = AddressSpace::from_u8(data[2])
            .map_err(|e| crate::Error::Protocol(e))?;
        let highest_address = u32::from_be_bytes([data[3], data[4], data[5], data[6]]);
        let flags = data[7];
        let read_only = flags & 0x01 != 0;

        let mut offset = 8;
        // If bit 1 of flags is set, lowest address is present (4 bytes)
        let lowest_address = if flags & 0x02 != 0 && data.len() >= offset + 4 {
            let la = u32::from_be_bytes([data[offset], data[offset+1], data[offset+2], data[offset+3]]);
            offset += 4;
            la
        } else {
            0
        };

        // Remaining bytes are a null-terminated description string
        let description = if offset < data.len() {
            let desc_bytes = &data[offset..];
            let end = desc_bytes.iter().position(|&b| b == 0).unwrap_or(desc_bytes.len());
            String::from_utf8_lossy(&desc_bytes[..end]).to_string()
        } else {
            String::new()
        };

        Ok(Self { space, highest_address, lowest_address, read_only, description })
    }
}

/// Read reply result
#[derive(Debug, Clone)]
pub enum ReadReply {
    /// Successful read
    Success {
        address: u32,
        space: AddressSpace,
        data: Vec<u8>,
    },
    /// Failed read
    Failed {
        address: u32,
        space: AddressSpace,
        error_code: u16,
        message: String,
    },
}

/// Outcome of matching a datagram against the read request in flight.
///
/// Carries no address or space: a caller only sees a result once the reply has
/// been identified as the answer to its own request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadReplyMatch {
    /// Not a read reply, or a reply to a different request.
    NotOurs,
    /// The request succeeded.
    Success { data: Vec<u8> },
    /// The peer reported that the request failed.
    Failed { error_code: u16, message: String },
}

/// Write reply result (sent only after a reply-pending acknowledgement).
#[derive(Debug, Clone)]
pub enum WriteReply {
    /// Successful write
    Success {
        address: u32,
        space: AddressSpace,
    },
    /// Failed write
    Failed {
        address: u32,
        space: AddressSpace,
        error_code: u16,
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_address_space_values() {
        assert_eq!(AddressSpace::Configuration.value(), 0xFD);
        assert_eq!(AddressSpace::AllMemory.value(), 0xFE);
        assert_eq!(AddressSpace::Cdi.value(), 0xFF);
    }

    // --- build_read tests ---

    #[test]
    fn test_build_read_cdi() {
        // CDI (0xFF) → embedded format: command 0x43, 7-byte payload, no space byte
        let frames = MemoryConfigCmd::build_read(0xAAA, 0xBBB, AddressSpace::Cdi, 0, 64).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data.len(), 7);
        assert_eq!(f.data[0], 0x20); // datagram type
        assert_eq!(f.data[1], 0x43); // embedded CDI read command
        assert_eq!(&f.data[2..6], &[0, 0, 0, 0]); // address 0
        assert_eq!(f.data[6], 64);   // count (no space byte between addr and count)
    }

    #[test]
    fn test_build_read_configuration() {
        // Configuration (0xFD) → embedded format: command 0x41, 7-byte payload, no space byte
        let frames = MemoryConfigCmd::build_read(0x111, 0x222, AddressSpace::Configuration, 0x100, 8).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data.len(), 7);
        assert_eq!(f.data[1], 0x41); // embedded Configuration read command
        assert_eq!(&f.data[2..6], &[0x00, 0x00, 0x01, 0x00]); // address 0x100
        assert_eq!(f.data[6], 8);    // count
    }

    #[test]
    fn test_build_read_acdi_user() {
        // AcdiUser (0xFB) → generic format: command 0x40, space byte 0xFB at [6], count at [7], 8-byte payload
        let frames = MemoryConfigCmd::build_read(0x333, 0x444, AddressSpace::AcdiUser, 0, 32).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data.len(), 8);
        assert_eq!(f.data[1], 0x40); // generic read command
        assert_eq!(&f.data[2..6], &[0, 0, 0, 0]); // address 0
        assert_eq!(f.data[6], 0xFB); // space byte: AcdiUser
        assert_eq!(f.data[7], 32);   // count
    }

    #[test]
    fn test_build_read_all_memory() {
        // AllMemory (0xFE) → embedded format: command 0x42, 7-byte payload
        let frames = MemoryConfigCmd::build_read(0x555, 0x666, AddressSpace::AllMemory, 0, 1).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data.len(), 7);
        assert_eq!(f.data[1], 0x42); // embedded AllMemory read command
    }

    // --- parse_read_reply tests ---

    #[test]
    fn test_parse_read_reply_success_embedded() {
        // Embedded CDI success reply: 0x53 (0x50 | 0x03) — no space byte, data at [6..]
        let data = vec![
            0x20, 0x53, // embedded CDI success
            0x00, 0x00, 0x00, 0x00, // address 0
            b'<', b'?', b'x', b'm', b'l', // payload at [6..]
        ];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Success { address, space, data } => {
                assert_eq!(address, 0);
                assert_eq!(space, AddressSpace::Cdi);
                assert_eq!(data, b"<?xml");
            }
            _ => panic!("Expected success reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_generic_with_space_byte() {
        // Generic success reply: 0x50 — space byte ALWAYS at [6], data at [7..]
        let data = vec![
            0x20, 0x50, // generic success
            0x00, 0x00, 0x00, 0x80, // address 0x80
            0xFF,       // space byte: CDI
            b'A', b'B', b'C', // payload at [7..]
        ];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Success { address, space, data } => {
                assert_eq!(address, 0x80);
                assert_eq!(space, AddressSpace::Cdi);
                assert_eq!(data, b"ABC");
            }
            _ => panic!("Expected success reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_generic_acdi_user() {
        // Generic success for AcdiUser (0xFB) — space byte at [6]
        let data = vec![
            0x20, 0x50,
            0x00, 0x00, 0x00, 0x00,
            0xFB, // space byte: AcdiUser
            b'N', b'a', b'm', b'e',
        ];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Success { space, data, .. } => {
                assert_eq!(space, AddressSpace::AcdiUser);
                assert_eq!(data, b"Name");
            }
            _ => panic!("Expected success reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_failed_embedded() {
        // Embedded CDI fail: 0x5B (0x58 | 0x03) — error code at [6-7], message at [8..]
        let data = vec![
            0x20, 0x5B, // embedded CDI failure
            0x00, 0x00, 0x00, 0x00, // address 0
            0x10, 0x82, // error code at [6-7]
            b'N', b'o', b't', b' ', b'f', b'o', b'u', b'n', b'd', 0x00,
        ];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Failed { address, space, error_code, message } => {
                assert_eq!(address, 0);
                assert_eq!(space, AddressSpace::Cdi);
                assert_eq!(error_code, 0x1082);
                assert_eq!(message, "Not found");
            }
            _ => panic!("Expected failed reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_failed_generic() {
        // Generic fail: 0x58 — space byte at [6], error code at [7-8]
        let data = vec![
            0x20, 0x58, // generic failure
            0x00, 0x00, 0x00, 0x00, // address 0
            0xFB, // space byte: AcdiUser
            0x10, 0x82, // error code at [7-8]
            b'E', b'r', b'r', 0x00,
        ];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Failed { space, error_code, message, .. } => {
                assert_eq!(space, AddressSpace::AcdiUser);
                assert_eq!(error_code, 0x1082);
                assert_eq!(message, "Err");
            }
            _ => panic!("Expected failed reply"),
        }
    }

    // --- parse_write_reply tests ---

    #[test]
    fn test_parse_write_reply_success_embedded_and_generic() {
        // (datagram, expected space) per S-9.7.4.2 section 4.9.
        let cases: [(&[u8], AddressSpace); 4] = [
            (&[0x20, 0x11, 0x00, 0x00, 0x01, 0x02], AddressSpace::Configuration),
            (&[0x20, 0x12, 0x00, 0x00, 0x01, 0x02], AddressSpace::AllMemory),
            (&[0x20, 0x13, 0x00, 0x00, 0x01, 0x02], AddressSpace::Cdi),
            (&[0x20, 0x10, 0x00, 0x00, 0x01, 0x02, 0xFB], AddressSpace::AcdiUser),
        ];
        for (data, expected_space) in cases {
            match MemoryConfigCmd::parse_write_reply(data) {
                Ok(WriteReply::Success { address, space }) => {
                    assert_eq!(address, 0x0102);
                    assert_eq!(space, expected_space);
                }
                other => panic!("expected Success for {:02X?}, got {:?}", data, other),
            }
        }
    }

    #[test]
    fn test_parse_write_reply_failed_embedded_and_generic() {
        let cases: [(&[u8], AddressSpace, &str); 4] = [
            (&[0x20, 0x19, 0x00, 0x00, 0x01, 0x02, 0x10, 0x83], AddressSpace::Configuration, ""),
            (&[0x20, 0x19, 0x00, 0x00, 0x01, 0x02, 0x10, 0x83, b'N', b'o', 0x00], AddressSpace::Configuration, "No"),
            (&[0x20, 0x18, 0x00, 0x00, 0x01, 0x02, 0xFB, 0x10, 0x83], AddressSpace::AcdiUser, ""),
            (&[0x20, 0x18, 0x00, 0x00, 0x01, 0x02, 0xFB, 0x10, 0x83, b'N', b'o', 0x00], AddressSpace::AcdiUser, "No"),
        ];
        for (data, expected_space, expected_message) in cases {
            match MemoryConfigCmd::parse_write_reply(data) {
                Ok(WriteReply::Failed { address, space, error_code, message }) => {
                    assert_eq!(address, 0x0102);
                    assert_eq!(space, expected_space);
                    assert_eq!(error_code, 0x1083);
                    assert_eq!(message, expected_message);
                }
                other => panic!("expected Failed for {:02X?}, got {:?}", data, other),
            }
        }
    }

    #[test]
    fn test_parse_write_reply_rejects_short_and_non_write_reply_data() {
        let cases: [&[u8]; 8] = [
            &[0x20, 0x11, 0x00, 0x00, 0x01],                         // truncated address
            &[0x20, 0x10, 0x00, 0x00, 0x01, 0x02],                   // generic, no space byte
            &[0x20, 0x19, 0x00, 0x00, 0x01, 0x02, 0x10],             // embedded failure, no code
            &[0x20, 0x18, 0x00, 0x00, 0x01, 0x02, 0xFB, 0x10],       // generic failure, no code
            &[0x20, 0x51, 0x00, 0x00, 0x01, 0x02],                   // read reply
            &[0x20, 0x58, 0x00, 0x00, 0x01, 0x02, 0xFB, 0x10, 0x83], // failed read reply
            &[0x20, 0x01, 0x00, 0x00, 0x01, 0x02],                   // write command, not a reply
            &[0x30, 0x11, 0x00, 0x00, 0x01, 0x02],                   // not memory config
        ];
        for data in cases {
            let result = MemoryConfigCmd::parse_write_reply(data);
            assert!(
                matches!(result, Err(Error::Protocol(_))),
                "expected protocol error for {:02X?}, got {:?}",
                data,
                result
            );
        }
    }

    // --- build_write tests (T004) ---

    #[test]
    fn test_build_write_configuration_embedded() {
        // Configuration (0xFD) → embedded format: write cmd 0x01 (0x41 - 0x40), no space byte
        let payload = vec![0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x00]; // "Hello\0"
        let frames = MemoryConfigCmd::build_write(0xAAA, 0xBBB, AddressSpace::Configuration, 0x100, &payload).unwrap();
        // Total datagram: 6 header + 6 data = 12 bytes → 2 CAN frames (8 + 4)
        assert!(frames.len() >= 1);
        // Reassemble all frame data to verify the full datagram content
        let full_data: Vec<u8> = frames.iter().flat_map(|f| f.data.iter().cloned()).collect();
        assert_eq!(full_data[0], 0x20); // datagram type
        assert_eq!(full_data[1], 0x01); // embedded Configuration write command
        assert_eq!(&full_data[2..6], &[0x00, 0x00, 0x01, 0x00]); // address 0x100
        assert_eq!(&full_data[6..], &payload); // data immediately after address (no space byte)
    }

    #[test]
    fn test_build_write_cdi_embedded() {
        // CDI (0xFF) → embedded format: write cmd 0x03
        let payload = vec![0x42];
        let frames = MemoryConfigCmd::build_write(0x111, 0x222, AddressSpace::Cdi, 0, &payload).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data[1], 0x03); // embedded CDI write command
        assert_eq!(&f.data[2..6], &[0, 0, 0, 0]); // address 0
        assert_eq!(&f.data[6..], &[0x42]); // data
    }

    #[test]
    fn test_build_write_acdi_user_generic() {
        // AcdiUser (0xFB) → generic format: write cmd 0x00, space byte 0xFB at [6]
        let payload = vec![0x4E, 0x61, 0x6D, 0x65, 0x00]; // "Name\0"
        let frames = MemoryConfigCmd::build_write(0x333, 0x444, AddressSpace::AcdiUser, 0x01, &payload).unwrap();
        assert!(frames.len() >= 1);
        let full_data: Vec<u8> = frames.iter().flat_map(|f| f.data.iter().cloned()).collect();
        assert_eq!(full_data[0], 0x20);
        assert_eq!(full_data[1], 0x00); // generic write command
        assert_eq!(&full_data[2..6], &[0x00, 0x00, 0x00, 0x01]); // address 1
        assert_eq!(full_data[6], 0xFB); // space byte: AcdiUser
        assert_eq!(&full_data[7..], &payload); // data after space byte
    }

    #[test]
    fn test_build_write_all_memory_embedded() {
        // AllMemory (0xFE) → embedded format: write cmd 0x02
        let payload = vec![0xFF];
        let frames = MemoryConfigCmd::build_write(0x555, 0x666, AddressSpace::AllMemory, 0, &payload).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data[1], 0x02); // embedded AllMemory write command
    }

    #[test]
    fn test_build_write_1_byte_payload() {
        // Boundary: minimum payload (1 byte)
        let frames = MemoryConfigCmd::build_write(0xAAA, 0xBBB, AddressSpace::Configuration, 0, &[0x42]).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data.len(), 7); // 0x20 + cmd + 4 addr + 1 data
    }

    #[test]
    fn test_build_write_64_byte_payload() {
        // Boundary: maximum payload (64 bytes)
        let payload = vec![0xAB; 64];
        let frames = MemoryConfigCmd::build_write(0xAAA, 0xBBB, AddressSpace::Configuration, 0, &payload).unwrap();
        assert!(!frames.is_empty());
        // Total datagram data: 6 header bytes + 64 payload = 70 bytes
    }

    #[test]
    fn test_build_write_0_byte_payload_error() {
        // Invalid: 0 bytes
        let result = MemoryConfigCmd::build_write(0xAAA, 0xBBB, AddressSpace::Configuration, 0, &[]);
        assert!(result.is_err());
    }

    #[test]
    fn test_build_write_65_byte_payload_error() {
        // Invalid: 65 bytes
        let payload = vec![0x00; 65];
        let result = MemoryConfigCmd::build_write(0xAAA, 0xBBB, AddressSpace::Configuration, 0, &payload);
        assert!(result.is_err());
    }

    // --- build_read_reply_success / build_read_reply_failed tests ---
    //
    // Codec-pair round-trip: encoder output parses back to the same
    // (space, address, payload/error_code) triple via parse_read_reply.

    #[test]
    fn test_build_read_reply_success_configuration_round_trip() {
        let payload = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let bytes = MemoryConfigCmd::build_read_reply_success(
            AddressSpace::Configuration, 0x00000010, &payload);
        // Embedded reply command: read_cmd(0x41) + 0x10 = 0x51.
        assert_eq!(&bytes[..6], &[0x20, 0x51, 0x00, 0x00, 0x00, 0x10]);
        assert_eq!(&bytes[6..], &payload[..]);
        // Round-trip through the decoder.
        match MemoryConfigCmd::parse_read_reply(&bytes).unwrap() {
            ReadReply::Success { address, space, data } => {
                assert_eq!(address, 0x00000010);
                assert_eq!(space, AddressSpace::Configuration);
                assert_eq!(data, payload);
            }
            other => panic!("expected Success, got {:?}", other),
        }
    }

    #[test]
    fn test_build_read_reply_success_cdi_round_trip() {
        let payload = vec![b'C', b'D', 0x00];
        let bytes = MemoryConfigCmd::build_read_reply_success(
            AddressSpace::Cdi, 0, &payload);
        // Embedded CDI reply command: read_cmd(0x43) + 0x10 = 0x53.
        assert_eq!(bytes[1], 0x53);
        match MemoryConfigCmd::parse_read_reply(&bytes).unwrap() {
            ReadReply::Success { address, space, data } => {
                assert_eq!(address, 0);
                assert_eq!(space, AddressSpace::Cdi);
                assert_eq!(data, payload);
            }
            other => panic!("expected Success, got {:?}", other),
        }
    }

    #[test]
    fn test_build_read_reply_failed_configuration_round_trip() {
        let bytes = MemoryConfigCmd::build_read_reply_failed(
            AddressSpace::Configuration, 0x0100, 0x1032);
        // Embedded FAILED reply command: read_cmd(0x41) + 0x18 = 0x59.
        assert_eq!(bytes, vec![0x20, 0x59, 0x00, 0x00, 0x01, 0x00, 0x10, 0x32]);
        match MemoryConfigCmd::parse_read_reply(&bytes).unwrap() {
            ReadReply::Failed { address, space, error_code, .. } => {
                assert_eq!(address, 0x0100);
                assert_eq!(space, AddressSpace::Configuration);
                assert_eq!(error_code, 0x1032);
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn test_build_read_reply_failed_cdi_round_trip() {
        let bytes = MemoryConfigCmd::build_read_reply_failed(
            AddressSpace::Cdi, 0x40, 0x1000);
        // Embedded CDI FAILED reply command: read_cmd(0x43) + 0x18 = 0x5B.
        assert_eq!(bytes[1], 0x5B);
        match MemoryConfigCmd::parse_read_reply(&bytes).unwrap() {
            ReadReply::Failed { address, space, error_code, .. } => {
                assert_eq!(address, 0x40);
                assert_eq!(space, AddressSpace::Cdi);
                assert_eq!(error_code, 0x1000);
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    // --- build_update_complete tests (T005) ---

    #[test]
    fn test_build_update_complete_payload() {
        let frames = MemoryConfigCmd::build_update_complete(0xAAA, 0xBBB).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data.len(), 2);
        assert_eq!(f.data[0], 0x20);
        assert_eq!(f.data[1], 0xA8);
    }

    #[test]
    fn test_build_update_complete_frame_construction() {
        let frames = MemoryConfigCmd::build_update_complete(0x123, 0x456).unwrap();
        assert_eq!(frames.len(), 1);
        // Verify it's a datagram addressed correctly
        let f = &frames[0];
        assert_eq!(f.data, vec![0x20, 0xA8]);
    }

    // --- AddressSpace::from_u8 tests (T052) ---

    #[test]
    fn test_address_space_from_u8() {
        assert_eq!(AddressSpace::from_u8(0xFB).unwrap(), AddressSpace::AcdiUser);
        assert_eq!(AddressSpace::from_u8(0xFC).unwrap(), AddressSpace::AcdiManufacturer);
        assert_eq!(AddressSpace::from_u8(0xFD).unwrap(), AddressSpace::Configuration);
        assert_eq!(AddressSpace::from_u8(0xFE).unwrap(), AddressSpace::AllMemory);
        assert_eq!(AddressSpace::from_u8(0xFF).unwrap(), AddressSpace::Cdi);
        // D17: Arbitrary spaces now return Other(n) instead of error
        assert_eq!(AddressSpace::from_u8(0x00).unwrap(), AddressSpace::Other(0x00));
        assert_eq!(AddressSpace::from_u8(0xFA).unwrap(), AddressSpace::Other(0xFA));
    }

    // --- T051: Proptest write encoding roundtrip ---

    use proptest::prelude::*;

    /// Strategy producing any valid AddressSpace variant.
    fn any_address_space() -> impl Strategy<Value = AddressSpace> {
        prop_oneof![
            Just(AddressSpace::AcdiUser),
            Just(AddressSpace::AcdiManufacturer),
            Just(AddressSpace::Configuration),
            Just(AddressSpace::AllMemory),
            Just(AddressSpace::Cdi),
            (0u8..=0xFAu8).prop_map(AddressSpace::Other),
        ]
    }

    proptest! {
        /// T051: For any (space, address, payload 1–4 bytes), build_write() encodes the
        /// address as big-endian bytes at offset 2–5 of the assembled datagram, and
        /// the payload follows immediately after the optional space byte.
        #[test]
        fn prop_build_write_address_roundtrip(
            address: u32,
            space in any_address_space(),
            payload in proptest::collection::vec(any::<u8>(), 1usize..=4usize),
        ) {
            let frames = MemoryConfigCmd::build_write(0x100, 0x200, space, address, &payload).unwrap();
            prop_assert!(!frames.is_empty());

            // Reassemble the full datagram by concatenating all frame data bytes
            let data: Vec<u8> = frames.iter().flat_map(|f| f.data.iter().copied()).collect();
            prop_assert!(data.len() >= 6, "Datagram too short: {}", data.len());

            // Address is always at bytes 2..6 (big-endian)
            let recovered_addr = u32::from_be_bytes([data[2], data[3], data[4], data[5]]);
            prop_assert_eq!(recovered_addr, address, "Address mismatch for space {:?}", space);

            // Payload offset: generic format (cmd==0x00) has an extra space byte at [6]
            let payload_start = if data[1] == 0x00 { 7 } else { 6 };
            prop_assert!(
                data.len() >= payload_start + payload.len(),
                "Datagram too short to contain payload: len={} payload_start={} payload_len={}",
                data.len(), payload_start, payload.len()
            );
            prop_assert_eq!(&data[payload_start..payload_start + payload.len()], payload.as_slice());
        }
    }

    // --- D17: AddressSpace::Other tests ---

    #[test]
    fn test_address_space_other_value_roundtrip() {
        // Other(n) should roundtrip through value() and from_u8()
        for n in 0u8..=0xFA {
            let space = AddressSpace::Other(n);
            assert_eq!(space.value(), n);
            assert_eq!(AddressSpace::from_u8(n).unwrap(), AddressSpace::Other(n));
        }
    }

    #[test]
    fn test_address_space_other_uses_generic_command_flag() {
        // Other spaces must use the generic format (0x40 flag)
        assert_eq!(AddressSpace::Other(0x00).command_flag(), 0x40);
        assert_eq!(AddressSpace::Other(0x50).command_flag(), 0x40);
        assert_eq!(AddressSpace::Other(0xFA).command_flag(), 0x40);
    }

    #[test]
    fn test_build_read_other_space() {
        // Reading from an Other(0x50) space should use generic format with space byte
        let frames = MemoryConfigCmd::build_read(0x100, 0x200, AddressSpace::Other(0x50), 0, 64).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data[1], 0x40); // generic read command
        assert_eq!(f.data[6], 0x50); // space byte
        assert_eq!(f.data[7], 64);   // count after space byte
    }

    #[test]
    fn test_build_write_other_space() {
        let frames = MemoryConfigCmd::build_write(0x100, 0x200, AddressSpace::Other(0x50), 0, &[0xAB]).unwrap();
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f.data[1], 0x00); // generic write command
        assert_eq!(f.data[6], 0x50); // space byte
        assert_eq!(f.data[7], 0xAB); // payload
    }

    // --- D21: AddressSpaceInfo::parse tests ---

    #[test]
    fn test_address_space_info_parse_minimal() {
        // Minimal reply: [0x20, 0x87, space=0xFF, highest(4), flags=0x00]
        let data = [0x20, 0x87, 0xFF, 0x00, 0x00, 0x10, 0x00, 0x00];
        let info = AddressSpaceInfo::parse(&data).unwrap();
        assert_eq!(info.space, AddressSpace::Cdi);
        assert_eq!(info.highest_address, 0x00001000);
        assert!(!info.read_only);
        assert_eq!(info.lowest_address, 0);
        assert_eq!(info.description, "");
    }

    #[test]
    fn test_address_space_info_parse_read_only() {
        let data = [0x20, 0x87, 0xFF, 0x00, 0x00, 0x10, 0x00, 0x01]; // flags=0x01 → read-only
        let info = AddressSpaceInfo::parse(&data).unwrap();
        assert!(info.read_only);
    }

    #[test]
    fn test_address_space_info_parse_with_lowest_address() {
        // flags=0x02 means lowest address is present
        let data = [0x20, 0x87, 0xFD, 0x00, 0x01, 0x00, 0x00, 0x02,
                     0x00, 0x00, 0x00, 0x80]; // lowest_address = 0x80
        let info = AddressSpaceInfo::parse(&data).unwrap();
        assert_eq!(info.space, AddressSpace::Configuration);
        assert_eq!(info.highest_address, 0x00010000);
        assert_eq!(info.lowest_address, 0x80);
        assert!(!info.read_only);
    }

    #[test]
    fn test_address_space_info_parse_with_description() {
        // No lowest address (flags=0x01, read-only), but has description
        let mut data = vec![0x20, 0x87, 0xFD, 0x00, 0x00, 0xFF, 0xFF, 0x01];
        data.extend_from_slice(b"Configuration\x00");
        let info = AddressSpaceInfo::parse(&data).unwrap();
        assert!(info.read_only);
        assert_eq!(info.description, "Configuration");
    }

    #[test]
    fn test_address_space_info_parse_with_lowest_and_description() {
        // flags=0x03 → read-only + lowest present
        let mut data = vec![0x20, 0x87, 0xFF, 0x00, 0x00, 0x20, 0x00, 0x03,
                            0x00, 0x00, 0x00, 0x00]; // lowest = 0
        data.extend_from_slice(b"CDI space\x00");
        let info = AddressSpaceInfo::parse(&data).unwrap();
        assert_eq!(info.space, AddressSpace::Cdi);
        assert!(info.read_only);
        assert_eq!(info.lowest_address, 0);
        assert_eq!(info.description, "CDI space");
    }

    #[test]
    fn test_address_space_info_parse_too_short() {
        let data = [0x20, 0x87, 0xFF, 0x00, 0x00];
        assert!(AddressSpaceInfo::parse(&data).is_err());
    }

    #[test]
    fn test_address_space_info_parse_wrong_command() {
        let data = [0x20, 0x84, 0xFF, 0x00, 0x00, 0x10, 0x00, 0x00]; // 0x84 is request, not reply
        assert!(AddressSpaceInfo::parse(&data).is_err());
    }

    // --- D22: Factory reset / reboot build tests ---

    #[test]
    fn test_build_factory_reset() {
        let node_id = NodeID::new([0x02, 0x01, 0x57, 0x40, 0x02, 0xD7]);
        let frames = MemoryConfigCmd::build_factory_reset(0x100, 0x200, node_id).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data, vec![0x20, 0xAA, 0x02, 0x01, 0x57, 0x40, 0x02, 0xD7]);
    }

    #[test]
    fn test_build_reboot() {
        let frames = MemoryConfigCmd::build_reboot(0x100, 0x200).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data, vec![0x20, 0xA9]);
    }

    #[test]
    fn test_build_get_address_space_info() {
        let frames = MemoryConfigCmd::build_get_address_space_info(0x100, 0x200, AddressSpace::Cdi).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data, vec![0x20, 0x84, 0xFF]);
    }

    #[test]
    fn test_build_get_address_space_info_other() {
        let frames = MemoryConfigCmd::build_get_address_space_info(0x100, 0x200, AddressSpace::Other(0x50)).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].data, vec![0x20, 0x84, 0x50]);
    }

    // --- parse_read_reply for non-standard address spaces ---

    #[test]
    fn test_parse_read_reply_generic_other_space() {
        // Generic format read reply for space 0x01 (non-embedded, uses space byte)
        // Command 0x50 (read reply, generic format, no error)
        // Address 0x00000100, space byte 0x01, payload [0xAA, 0xBB]
        let data = vec![0x20, 0x50, 0x00, 0x00, 0x01, 0x00, 0x01, 0xAA, 0xBB];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Success { address, space, data } => {
                assert_eq!(address, 0x0100);
                assert_eq!(space, AddressSpace::Other(0x01));
                assert_eq!(data, vec![0xAA, 0xBB]);
            }
            ReadReply::Failed { .. } => panic!("Expected success reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_generic_space_fb() {
        // Space 0xFB = AcdiUser in generic format
        let data = vec![0x20, 0x50, 0x00, 0x00, 0x00, 0x00, 0xFB, 0x42];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Success { space, data, .. } => {
                assert_eq!(space, AddressSpace::AcdiUser);
                assert_eq!(data, vec![0x42]);
            }
            ReadReply::Failed { .. } => panic!("Expected success reply"),
        }
    }

    #[test]
    fn test_parse_read_reply_generic_failed_other_space() {
        // Generic format, failure for Other(0x01)
        // Command 0x58 (0x50 | 0x08 fail), space 0x01, error code 0x1037
        let data = vec![0x20, 0x58, 0x00, 0x00, 0x01, 0x00, 0x01, 0x10, 0x37];
        let reply = MemoryConfigCmd::parse_read_reply(&data).unwrap();
        match reply {
            ReadReply::Failed { space, error_code, .. } => {
                assert_eq!(space, AddressSpace::Other(0x01));
                assert_eq!(error_code, 0x1037);
            }
            ReadReply::Success { .. } => panic!("Expected failure reply"),
        }
    }

    #[test]
    fn test_build_read_reply_generic_space_round_trips() {
        let success = MemoryConfigCmd::build_read_reply_success(AddressSpace::AcdiUser, 0x40, b"Name");
        match MemoryConfigCmd::parse_read_reply(&success).unwrap() {
            ReadReply::Success { address, space, data } => {
                assert_eq!((address, space), (0x40, AddressSpace::AcdiUser));
                assert_eq!(data, b"Name");
            }
            other => panic!("expected Success, got {:?}", other),
        }

        let failed = MemoryConfigCmd::build_read_reply_failed(AddressSpace::AcdiUser, 0x40, 0x1082);
        match MemoryConfigCmd::parse_read_reply(&failed).unwrap() {
            ReadReply::Failed { address, space, error_code, .. } => {
                assert_eq!((address, space, error_code), (0x40, AddressSpace::AcdiUser, 0x1082));
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn test_match_read_reply_establishes_identity_before_outcome() {
        use ReadReplyMatch::{Failed, NotOurs, Success};
        let ok = |data: &[u8]| Success { data: data.to_vec() };
        let failed = || Failed { error_code: 0x1082, message: String::new() };
        // (datagram, requested space, expected); requested address is 0x40.
        let cases: [(&[u8], u8, ReadReplyMatch); 13] = [
            (&[0x20, 0x53, 0, 0, 0, 0x40, b'A'], 0xFF, ok(b"A")),
            (&[0x20, 0x5B, 0, 0, 0, 0x40, 0x10, 0x82], 0xFF, failed()),
            // Embedded and generic forms name the same space.
            (&[0x20, 0x50, 0, 0, 0, 0x40, 0xFF, b'A'], 0xFF, ok(b"A")),
            (&[0x20, 0x58, 0, 0, 0, 0x40, 0xFB, 0x10, 0x82], 0xFB, failed()),
            // Another address, success or failure.
            (&[0x20, 0x53, 0, 0, 0, 0x00, b'A'], 0xFF, NotOurs),
            (&[0x20, 0x5B, 0, 0, 0, 0x00, 0x10, 0x82], 0xFF, NotOurs),
            // Another space, success or failure.
            (&[0x20, 0x51, 0, 0, 0, 0x40, b'A'], 0xFF, NotOurs),
            (&[0x20, 0x59, 0, 0, 0, 0x40, 0x10, 0x82], 0xFF, NotOurs),
            // Not a memory-config read reply.
            (&[], 0xFF, NotOurs),
            (&[0x20], 0xFF, NotOurs),
            (&[0x30, 0x53, 0, 0, 0, 0x40], 0xFF, NotOurs),
            (&[0x20, 0x13, 0, 0, 0, 0x40], 0xFF, NotOurs),
            (&[0x20, 0x87, 0xFF, 0, 0, 0, 0x40, 0], 0xFF, NotOurs),
        ];
        for (datagram, space, expected) in cases {
            let actual = MemoryConfigCmd::match_read_reply(datagram, space, 0x40).unwrap();
            assert_eq!(actual, expected, "datagram {:02X?}", datagram);
        }
        // A read reply that cannot be parsed is an error, not someone else's.
        assert!(MemoryConfigCmd::match_read_reply(&[0x20, 0x53, 0, 0], 0xFF, 0x40).is_err());
    }
}

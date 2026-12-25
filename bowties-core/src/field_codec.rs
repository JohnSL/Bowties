//! Raw bytes <-> `ConfigValue` for every CDI leaf type.
//!
//! The single owner of how a field's bytes are read and written, so the config
//! tree, re-read and the Sync Panel all see the same value for the same bytes.

use crate::node_tree::{ConfigValue, LeafType};

// ── Decoding ────────────────────────────────────────────────────────────────

/// Decode a field's raw bytes into a typed `ConfigValue`.
///
/// Returns `None` for types without a value (Action, Blob) and when `raw` is
/// too short for the field.
pub fn decode(leaf_type: LeafType, size: u32, raw: &[u8]) -> Option<ConfigValue> {
    match leaf_type {
        LeafType::Int => {
            let val = match size {
                1 => raw.first().map(|&b| b as i64),
                2 if raw.len() >= 2 => Some(i16::from_be_bytes([raw[0], raw[1]]) as i64),
                4 if raw.len() >= 4 => {
                    Some(i32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as i64)
                }
                8 if raw.len() >= 8 => Some(i64::from_be_bytes([
                    raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
                ])),
                _ => None,
            };
            val.map(|v| ConfigValue::Int { value: v })
        }
        LeafType::String => {
            // CDI strings are NUL-terminated UTF-8 within `size` bytes.
            // 0xFF bytes are uninitialized flash on LCC nodes — strip them out
            // (0xFF never occurs in UTF-8). Malformed input becomes U+FFFD.
            let text: Vec<u8> = raw
                .iter()
                .take(size as usize)
                .take_while(|&&b| b != 0)
                .copied()
                .filter(|&b| b != 0xFF)
                .collect();
            Some(ConfigValue::String {
                value: String::from_utf8_lossy(&text).into_owned(),
            })
        }
        LeafType::EventId => {
            if raw.len() >= 8 {
                let mut bytes = [0u8; 8];
                bytes.copy_from_slice(&raw[..8]);
                let hex = lcc_rs::EventID::new(bytes).to_canonical();
                Some(ConfigValue::EventId { bytes, hex })
            } else {
                None
            }
        }
        LeafType::Float => {
            match size {
                2 if raw.len() >= 2 => {
                    let bits = u16::from_be_bytes([raw[0], raw[1]]);
                    Some(ConfigValue::Float { value: f16_bits_to_f64(bits) })
                }
                4 if raw.len() >= 4 => {
                    let val = f32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
                    Some(ConfigValue::Float { value: val as f64 })
                }
                8 if raw.len() >= 8 => {
                    let val = f64::from_be_bytes([
                        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
                    ]);
                    Some(ConfigValue::Float { value: val })
                }
                _ => None,
            }
        }
        // Action, Blob and Unknown don't carry user-editable values
        LeafType::Action | LeafType::Blob | LeafType::Unknown => None,
    }
}

/// Decode an IEEE 754 half-precision (float16) bit pattern to f64.
fn f16_bits_to_f64(bits: u16) -> f64 {
    let sign = ((bits as u32) >> 15) << 31;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let mantissa = (bits & 0x3FF) as u32;
    let f32_bits: u32 = if exp == 0 {
        // Zero and subnormals are a count of 2^-24 steps.
        sign | (mantissa as f32 * 2.0f32.powi(-24)).to_bits()
    } else if exp == 31 {
        sign | 0x7F80_0000 | (mantissa << 13) // Inf/NaN
    } else {
        sign | ((exp + 112) << 23) | (mantissa << 13)
    };
    f32::from_bits(f32_bits) as f64
}

// ── Encoding ────────────────────────────────────────────────────────────────

/// Encode an f64 as IEEE 754 half-precision (binary16), big-endian.
/// Rounds to the nearest value, ties away from zero (as JMRI does).
fn f64_to_f16_bytes(v: f64) -> [u8; 2] {
    if v.is_nan() {
        return 0x7E00u16.to_be_bytes(); // quiet NaN
    }
    let sign = if v.is_sign_negative() { 0x8000u16 } else { 0 };
    let abs = v.abs();
    // The f64 exponent is exact; log2() rounds up just below a power of two.
    let exp = ((abs.to_bits() >> 52) as i32 - 1023).max(-14);
    let magnitude = if exp > 15 {
        0x7C00 // overflow and infinity
    } else {
        // Count of steps of this exponent's spacing, including the implicit bit.
        let units = (abs / 2.0f64.powi(exp - 10)).round() as u16;
        // Add, so that rounding up carries into the exponent (JMRI loses it).
        (((exp + 14) as u16) << 10) + units
    };
    (sign | magnitude).to_be_bytes()
}

/// Encode a `ConfigValue` to the raw bytes of a `size`-byte field.
pub fn encode(value: &ConfigValue, size: u32) -> Vec<u8> {
    match value {
        ConfigValue::Int { value: v } => {
            match size {
                1 => vec![*v as u8],
                2 => (*v as i16).to_be_bytes().to_vec(),
                4 => (*v as i32).to_be_bytes().to_vec(),
                8 => v.to_be_bytes().to_vec(),
                _ => vec![*v as u8],
            }
        }
        ConfigValue::String { value: s } => {
            // Keep the longest whole-character prefix that leaves room for the
            // NUL, then NUL-pad to the full field size.
            let mut end = s.len().min((size as usize).saturating_sub(1));
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            let mut bytes = s.as_bytes()[..end].to_vec();
            bytes.resize(size as usize, 0);
            bytes
        }
        ConfigValue::EventId { bytes, .. } => bytes.to_vec(),
        ConfigValue::Float { value: v } => {
            match size {
                2 => f64_to_f16_bytes(*v).to_vec(),
                8 => v.to_be_bytes().to_vec(),
                _ => (*v as f32).to_be_bytes().to_vec(), // default: 4-byte f32
            }
        }
    }
}

// ── Comparing ───────────────────────────────────────────────────────────────

/// Whether writing a layout value would change what a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredMatch {
    Same,
    Different,
    /// The field cannot hold the layout value.
    CannotHold,
}

/// Would writing `layout` leave the board's stored value unchanged?
pub fn compare_stored(
    leaf_type: LeafType,
    size: u32,
    board: &ConfigValue,
    layout: &ConfigValue,
) -> StoredMatch {
    // An integer fits as a signed or an unsigned number of `size` bytes.
    if let ConfigValue::Int { value } = layout {
        let fits = match size {
            1 | 2 | 4 => {
                let bits = 8 * size;
                (-(1i64 << (bits - 1))..(1i64 << bits)).contains(value)
            }
            8 => true,
            _ => false,
        };
        if !fits {
            return StoredMatch::CannotHold;
        }
    }
    let Some(stored) = decode(leaf_type, size, &encode(layout, size)) else {
        return StoredMatch::CannotHold;
    };
    // The board's value is never encoded: that would cut text that fills its
    // field without a terminator.
    let same = |other: &ConfigValue| match (board, other) {
        (ConfigValue::Float { value: a }, ConfigValue::Float { value: b }) => {
            a == b || (a.is_nan() && b.is_nan())
        }
        _ => board == other,
    };
    if same(layout) || same(&stored) {
        StoredMatch::Same
    } else {
        StoredMatch::Different
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── decode ────────────────────────────────────────────────────

    #[test]
    fn decode_int_1byte() {
        let result = decode(LeafType::Int, 1, &[0xAB]);
        match result {
            Some(ConfigValue::Int { value }) => assert_eq!(value, 0xAB),
            other => panic!("Expected Int, got {:?}", other),
        }
    }

    #[test]
    fn decode_int_2byte_signed() {
        // 0xFF, 0xFE = -2 as big-endian i16
        let result = decode(LeafType::Int, 2, &[0xFF, 0xFE]);
        match result {
            Some(ConfigValue::Int { value }) => assert_eq!(value, -2_i64),
            other => panic!("Expected Int, got {:?}", other),
        }
    }

    #[test]
    fn decode_int_4byte() {
        let result = decode(LeafType::Int, 4, &[0x00, 0x00, 0x03, 0xE8]);
        match result {
            Some(ConfigValue::Int { value }) => assert_eq!(value, 1000),
            other => panic!("Expected Int, got {:?}", other),
        }
    }

    #[test]
    fn decode_int_8byte_signed() {
        let bytes = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        let result = decode(LeafType::Int, 8, &bytes);
        match result {
            Some(ConfigValue::Int { value }) => assert_eq!(value, -1_i64),
            other => panic!("Expected Int, got {:?}", other),
        }
    }

    #[test]
    fn decode_int_short_data_returns_none() {
        // size=2 but only 1 byte of data → None
        let result = decode(LeafType::Int, 2, &[0xAA]);
        assert!(result.is_none(), "Expected None for insufficient data");
    }

    #[test]
    fn decode_string_nul_termination() {
        let raw = b"Hello\0Extra\0".to_vec();
        let result = decode(LeafType::String, 12, &raw);
        match result {
            Some(ConfigValue::String { value }) => assert_eq!(value, "Hello"),
            other => panic!("Expected String, got {:?}", other),
        }
    }

    #[test]
    fn decode_string_without_nul_uses_the_whole_field() {
        let result = decode(LeafType::String, 4, b"abcd");
        assert_eq!(result, Some(ConfigValue::String { value: "abcd".into() }));
    }

    #[test]
    fn decode_string_erased_flash_is_empty() {
        let result = decode(LeafType::String, 8, &[0xFF; 8]);
        assert_eq!(result, Some(ConfigValue::String { value: String::new() }));
    }

    #[test]
    fn decode_string_ff_pruning() {
        // 0xFF bytes (flash-uninitialized) must be filtered out before NUL-stop
        let raw = vec![b'H', b'i', 0xFF, b'C', 0x00];
        let result = decode(LeafType::String, 5, &raw);
        match result {
            Some(ConfigValue::String { value }) => assert_eq!(value, "HiC"),
            other => panic!("Expected String, got {:?}", other),
        }
    }

    #[test]
    fn decode_event_id_8byte() {
        let raw: Vec<u8> = vec![0x05, 0x02, 0x01, 0x02, 0x03, 0x00, 0x00, 0x01];
        let result = decode(LeafType::EventId, 8, &raw);
        match result {
            Some(ConfigValue::EventId { bytes, hex }) => {
                assert_eq!(bytes, [0x05, 0x02, 0x01, 0x02, 0x03, 0x00, 0x00, 0x01]);
                assert_eq!(hex, "0502010203000001");
            }
            other => panic!("Expected EventId, got {:?}", other),
        }
    }

    #[test]
    fn decode_event_id_too_short_returns_none() {
        let result = decode(LeafType::EventId, 8, &[0x01, 0x02, 0x03]);
        assert!(result.is_none());
    }

    #[test]
    fn decode_float() {
        // 1.0f32 in big-endian bytes = [0x3F, 0x80, 0x00, 0x00]
        let raw: Vec<u8> = vec![0x3F, 0x80, 0x00, 0x00];
        let result = decode(LeafType::Float, 4, &raw);
        match result {
            Some(ConfigValue::Float { value }) => {
                assert!((value - 1.0_f64).abs() < 1e-6, "Expected 1.0, got {}", value);
            }
            other => panic!("Expected Float, got {:?}", other),
        }
    }

    #[test]
    fn decode_action_returns_none() {
        let result = decode(LeafType::Action, 1, &[0x01]);
        assert!(result.is_none(), "Action should always return None");
    }

    #[test]
    fn decode_blob_returns_none() {
        let result = decode(LeafType::Blob, 4, &[0x01, 0x02, 0x03, 0x04]);
        assert!(result.is_none(), "Blob should always return None");
    }

    #[test]
    fn decode_float_f16() {
        // 0x3C00 = 1.0 in IEEE 754 half-precision (big-endian)
        let raw: Vec<u8> = vec![0x3C, 0x00];
        let result = decode(LeafType::Float, 2, &raw);
        match result {
            Some(ConfigValue::Float { value }) => {
                assert!((value - 1.0_f64).abs() < 1e-3, "Expected ≈1.0, got {}", value);
            }
            other => panic!("Expected Float, got {:?}", other),
        }
    }

    #[test]
    fn decode_float_f16_zero() {
        let raw: Vec<u8> = vec![0x00, 0x00];
        let result = decode(LeafType::Float, 2, &raw);
        match result {
            Some(ConfigValue::Float { value }) => assert_eq!(value, 0.0_f64),
            other => panic!("Expected Float, got {:?}", other),
        }
    }

    #[test]
    fn decode_float_f16_subnormals() {
        let step = 2.0f64.powi(-24);
        // (positive bits, value)
        let cases = [(0x0001u16, step), (0x0200, 2.0f64.powi(-15)), (0x03FF, 1023.0 * step)];
        for (bits, value) in cases {
            for (bits, value) in [(bits, value), (bits | 0x8000, -value)] {
                let decoded = decode(LeafType::Float, 2, &bits.to_be_bytes());
                assert_eq!(decoded, Some(ConfigValue::Float { value }), "{bits:#06x}");
            }
        }
    }

    #[test]
    fn decode_float_f64() {
        // 1.5f64 in big-endian
        let raw = 1.5f64.to_be_bytes().to_vec();
        let result = decode(LeafType::Float, 8, &raw);
        match result {
            Some(ConfigValue::Float { value }) => {
                assert!((value - 1.5_f64).abs() < f64::EPSILON, "Expected 1.5, got {}", value);
            }
            other => panic!("Expected Float, got {:?}", other),
        }
    }

    #[test]
    fn decode_float_insufficient_data_returns_none() {
        // size=4 but only 2 bytes → None
        let result = decode(LeafType::Float, 4, &[0x3F, 0x80]);
        assert!(result.is_none(), "Insufficient data should return None");
    }

    // ── text ────────────────────────────────────────────────────────────────

    #[test]
    fn text_round_trips_as_utf8() {
        // 2-, 3- and 4-byte characters
        for text in ["Zürich", "5 €", "Yard 🚂"] {
            let mut board = text.as_bytes().to_vec();
            board.resize(32, 0);

            let decoded = decode(LeafType::String, 32, &board).unwrap();
            assert_eq!(decoded, ConfigValue::String { value: text.to_string() });
            assert_eq!(encode(&decoded, 32), board);
        }
    }

    #[test]
    fn text_too_long_is_cut_between_characters() {
        // (text, field size, expected field bytes)
        let cases: [(&str, u32, &[u8]); 7] = [
            ("abcdef", 4, b"abc\0"),
            ("abü", 4, b"ab\0\0"),
            ("a€", 4, b"a\0\0\0"),
            ("a🚂b", 5, b"a\0\0\0\0"),
            ("abü", 5, "abü\0".as_bytes()),
            ("ü", 1, b"\0"),
            ("ü", 0, b""),
        ];
        for (text, size, expected) in cases {
            let value = ConfigValue::String { value: text.to_string() };
            assert_eq!(encode(&value, size), expected, "{text:?} into {size} bytes");
        }
    }

    // ── Float serialization ─────────────────────────────────────────────────

    #[test]
    fn test_serialize_float_f32() {
        let val = ConfigValue::Float { value: 1.5f64 };
        let bytes = encode(&val, 4);
        assert_eq!(bytes, 1.5f32.to_be_bytes().to_vec());
    }

    #[test]
    fn test_serialize_float_f64() {
        let val = ConfigValue::Float { value: 1.5f64 };
        let bytes = encode(&val, 8);
        assert_eq!(bytes, 1.5f64.to_be_bytes().to_vec());
    }

    #[test]
    fn test_serialize_float_f16_one() {
        // 1.0 in f16 big-endian = [0x3C, 0x00]
        let val = ConfigValue::Float { value: 1.0f64 };
        let bytes = encode(&val, 2);
        assert_eq!(bytes, vec![0x3Cu8, 0x00u8]);
    }

    #[test]
    fn test_serialize_float_f16_zero() {
        let val = ConfigValue::Float { value: 0.0f64 };
        let bytes = encode(&val, 2);
        assert_eq!(bytes, vec![0x00u8, 0x00u8]);
    }

    #[test]
    fn test_serialize_float_f16_negative_one() {
        // -1.0 in f16 = [0xBC, 0x00]
        let val = ConfigValue::Float { value: -1.0f64 };
        let bytes = encode(&val, 2);
        assert_eq!(bytes, vec![0xBCu8, 0x00u8]);
    }

    // ── f64_to_f16_bytes known values ───────────────────────────────────────

    #[test]
    fn test_f64_to_f16_bytes_one() {
        assert_eq!(f64_to_f16_bytes(1.0f64), [0x3Cu8, 0x00u8]);
    }

    #[test]
    fn test_f64_to_f16_bytes_zero() {
        assert_eq!(f64_to_f16_bytes(0.0f64), [0x00u8, 0x00u8]);
    }

    #[test]
    fn test_f64_to_f16_bytes_pos_inf() {
        // +inf in f16 = 0x7C00
        assert_eq!(f64_to_f16_bytes(f64::INFINITY), [0x7Cu8, 0x00u8]);
    }

    #[test]
    fn test_f64_to_f16_bytes_neg_inf() {
        // -inf in f16 = 0xFC00
        assert_eq!(f64_to_f16_bytes(f64::NEG_INFINITY), [0xFCu8, 0x00u8]);
    }

    #[test]
    fn test_f64_to_f16_bytes_nan() {
        // quiet NaN in f16 = 0x7E00
        assert_eq!(f64_to_f16_bytes(f64::NAN), [0x7Eu8, 0x00u8]);
    }

    #[test]
    fn f16_encoding_rounds_to_nearest() {
        let p = |e: i32| 2.0f64.powi(e);
        let below_min_normal = f64::from_bits(p(-14).to_bits() - 1);
        // (value, expected bits of the positive value)
        let cases: [(f64, u16); 15] = [
            (1.9999, 0x4000),
            (65504.0, 0x7BFF),
            (65519.0, 0x7BFF),
            (65520.0, 0x7C00),
            (65535.0, 0x7C00),
            (65536.0, 0x7C00),
            (1e300, 0x7C00),
            (p(-14), 0x0400),
            (below_min_normal, 0x0400),
            (p(-24), 0x0001),
            (0.75 * p(-24), 0x0001),
            (p(-25), 0x0001), // tie goes away from zero
            (0.25 * p(-24), 0x0000),
            (f64::from_bits(1), 0x0000),
            (2049.0, 0x6801), // tie goes away from zero: 2050
        ];
        for (value, bits) in cases {
            for (value, bits) in [(value, bits), (-value, bits | 0x8000)] {
                let encoded = encode(&ConfigValue::Float { value }, 2);
                assert_eq!(encoded, bits.to_be_bytes(), "{value:e} should be {bits:#06x}");
            }
        }
    }

    #[test]
    fn f16_every_pattern_survives_decode_then_encode() {
        let is_nan = |bits: u16| bits & 0x7C00 == 0x7C00 && bits & 0x03FF != 0;
        for bits in 0..=u16::MAX {
            let decoded = decode(LeafType::Float, 2, &bits.to_be_bytes()).unwrap();
            let encoded = encode(&decoded, 2);
            let back = u16::from_be_bytes([encoded[0], encoded[1]]);
            if is_nan(bits) {
                assert!(is_nan(back), "NaN {bits:#06x} became {back:#06x}");
            } else {
                assert_eq!(back, bits, "{bits:#06x} became {back:#06x}");
            }
        }
    }

    // ── Int serialization ───────────────────────────────────────────────────

    #[test]
    fn test_serialize_int_1_byte() {
        let val = ConfigValue::Int { value: 42 };
        assert_eq!(encode(&val, 1), vec![42u8]);
    }

    #[test]
    fn test_serialize_int_2_bytes() {
        let val = ConfigValue::Int { value: 0x0102 };
        assert_eq!(encode(&val, 2), vec![0x01u8, 0x02u8]);
    }

    #[test]
    fn test_serialize_int_4_bytes() {
        let val = ConfigValue::Int { value: 0x01020304 };
        assert_eq!(encode(&val, 4), vec![0x01u8, 0x02, 0x03, 0x04]);
    }

    // ── comparing ───────────────────────────────────────────────────────────

    #[test]
    fn a_layout_value_is_the_same_when_writing_it_would_change_nothing() {
        use StoredMatch::{CannotHold, Different, Same};
        let int = |value| ConfigValue::Int { value };
        let float = |value| ConfigValue::Float { value };
        let text = |value: &str| ConfigValue::String { value: value.to_string() };
        let event = |last| {
            let bytes = [5, 2, 1, 2, 3, 0, 0, last];
            ConfigValue::EventId { bytes, hex: lcc_rs::EventID::new(bytes).to_canonical() }
        };
        // What a board holding `raw` reads as.
        let read = |leaf_type, size, raw: &[u8]| decode(leaf_type, size, raw).unwrap();
        let stored = |leaf_type, size, value: ConfigValue| {
            read(leaf_type, size, &encode(&value, size))
        };
        use LeafType::{EventId, Float, Int, String as Text};

        // (type, size, board value, layout value, expected)
        let cases = [
            (Int, 1, int(5), int(5), Same),
            (Int, 1, int(5), int(6), Different),
            (Float, 2, stored(Float, 2, float(0.1)), float(0.1), Same),
            (Float, 4, stored(Float, 4, float(0.1)), float(0.1), Same),
            (Float, 4, stored(Float, 4, float(0.1)), float(0.2), Different),
            (Float, 2, float(f64::NAN), float(f64::NAN), Same),
            (Float, 8, float(f64::NAN), float(f64::NAN), Same),
            (Float, 4, float(1.0), float(f64::NAN), Different),
            (Text, 8, text("abcdefg"), text("abcdefghij"), Same),
            (Text, 8, read(Text, 8, b"abcdefgh"), text("abcdefgh"), Same),
            (Text, 8, read(Text, 8, b"abcdefgh"), text("abcdefg"), Different),
            (EventId, 8, event(1), event(1), Same),
            (EventId, 8, event(1), event(2), Different),
            (Int, 1, int(255), int(-1), Same),
            (Int, 2, int(-25536), int(40000), Same),
            (Int, 4, int(-1), int(u32::MAX as i64), Same),
            (Int, 8, int(-1), int(-1), Same),
            (Int, 1, int(44), int(300), CannotHold),
            (Int, 1, int(127), int(-129), CannotHold),
            (Int, 2, int(0), int(65536), CannotHold),
            (Int, 4, int(0), int(1 << 32), CannotHold),
            (Int, 3, int(1), int(1), CannotHold),
            (Float, 3, float(1.0), float(1.0), CannotHold),
        ];
        for (leaf_type, size, board, layout, expected) in cases {
            assert_eq!(
                compare_stored(leaf_type, size, &board, &layout),
                expected,
                "{leaf_type:?}{size}: board {board:?}, layout {layout:?}"
            );
        }
    }
}

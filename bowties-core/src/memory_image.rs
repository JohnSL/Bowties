//! Bytes read from a node's memory spaces, held by address.
//!
//! Modelled on JMRI/OpenLCB_Java `MemorySpaceCache.read(offset, len)`:
//! producers insert bytes at any address in any chunk size, and consumers ask
//! for the range they need. A range is returned only when all of it is present,
//! so a partial value can never be taken for a complete one.

use std::collections::BTreeMap;

/// Sparse image of node memory, keyed by `(space, address)`.
#[derive(Debug, Clone, Default)]
pub struct MemoryImage {
    bytes: BTreeMap<(u8, u32), u8>,
}

impl MemoryImage {
    /// Record `data` as the bytes starting at `address`. Bytes already held at
    /// those addresses are replaced; bytes past `u32::MAX` are dropped.
    pub fn insert(&mut self, space: u8, address: u32, data: &[u8]) {
        self.bytes.extend(
            (address..=u32::MAX)
                .zip(data)
                .map(|(at, &byte)| ((space, at), byte)),
        );
    }

    /// The `len` bytes starting at `address`, or `None` unless all are present.
    pub fn read(&self, space: u8, address: u32, len: u32) -> Option<Vec<u8>> {
        if len == 0 {
            return Some(Vec::new());
        }
        let last = address.checked_add(len - 1)?;
        let found: Vec<u8> = self
            .bytes
            .range((space, address)..=(space, last))
            .map(|(_, &byte)| byte)
            .collect();
        (found.len() == len as usize).then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_returned_only_when_wholly_present() {
        let mut image = MemoryImage::default();
        // Inserted out of address order; 8..12 is missing from space 253.
        image.insert(253, 4, &[4, 5, 6, 7]);
        image.insert(253, 0, &[0, 1, 2, 3]);
        image.insert(253, 12, &[12, 13]);
        image.insert(251, 8, &[80, 81, 82, 83]);

        assert_eq!(image.read(253, 0, 8), Some(vec![0, 1, 2, 3, 4, 5, 6, 7]));
        assert_eq!(image.read(253, 5, 2), Some(vec![5, 6]));
        assert_eq!(image.read(253, 0, 14), None, "gap in the middle");
        assert_eq!(image.read(253, 6, 4), None, "runs past the end");
        assert_eq!(image.read(253, 8, 4), None, "other space does not fill it");
        assert_eq!(image.read(251, 8, 4), Some(vec![80, 81, 82, 83]));

        // Overlapping inserts: the latest bytes win.
        image.insert(253, 2, &[22, 23, 24]);
        assert_eq!(image.read(253, 0, 6), Some(vec![0, 1, 22, 23, 24, 5]));

        // Top of the address space: nothing wraps around to address 0.
        image.insert(254, u32::MAX - 1, &[1, 2, 3]);
        assert_eq!(image.read(254, u32::MAX - 1, 2), Some(vec![1, 2]));
        assert_eq!(image.read(254, u32::MAX, 2), None);
        assert_eq!(image.read(254, 0, 1), None);
    }
}

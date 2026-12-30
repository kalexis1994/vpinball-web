//! Reuse validated entry ranges without putting a large firmware ZIP in the player heap.
use crate::{BundleIndex, FileRole, Firmware, bundle::HEADER, format};
use std::io;

impl BundleIndex {
    /// Append this footer to a VPB header and all non-firmware ranges in order.
    /// Only offsets and the firmware declaration change. Payload hashes stay intact.
    pub fn without_firmware_footer(&self) -> io::Result<Vec<u8>> {
        let mut projected = self.clone();
        projected.firmware = Firmware::Undeclared {};
        projected
            .files
            .retain(|file| file.role != FileRole::Firmware);
        let mut offset = HEADER.len() as u64;
        for file in &mut projected.files {
            file.offset = offset;
            offset = offset
                .checked_add(file.stored_size)
                .ok_or_else(|| format::invalid("payload offset overflow"))?;
        }
        projected.validate(offset)?;
        let mut bytes = Vec::new();
        format::write_index(&projected, &mut bytes)?;
        Ok(bytes)
    }
}

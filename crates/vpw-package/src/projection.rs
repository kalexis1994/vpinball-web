//! Reuse validated entry ranges without putting a large firmware ZIP in the player heap.
use crate::{BundleIndex, FileRole, Firmware, bundle::HEADER, format};
use std::io;

impl BundleIndex {
    /// The host pages firmware and external media separately. Preserve the
    /// original compressed ranges and hashes for the remaining entries.
    pub fn player_footer(&self) -> io::Result<Vec<u8>> {
        let mut projected = self.clone();
        projected.firmware = Firmware::Undeclared {};
        projected
            .files
            .retain(|file| !matches!(file.role, FileRole::Firmware | FileRole::Media));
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

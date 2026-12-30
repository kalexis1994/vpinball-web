use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const HEADER: &[u8; 8] = b"VPW\x1a\x01\0\0\0";
const FOOTER_BYTES: u64 = 4 + 32;
const MAX_MANIFEST_BYTES: u32 = 1024 * 1024;
pub(crate) const MAX_FILES: usize = 512;
const MAX_FILE_BYTES: u64 = 2 << 30;
const MAX_TOTAL_BYTES: u64 = 4 << 30;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub rom_set: Option<String>,
    pub files: Vec<Entry>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub original_size: u64,
    pub compressed_size: u64,
    pub sha256: String,
}

pub(crate) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn valid_filename(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.ends_with([' ', '.'])
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let device = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !["COM", "LPT"].iter().any(|prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|suffix| suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix))
    })
}

impl Manifest {
    /// The only allowed archive is the ZIP matching the declared set.
    pub fn rom_index(&self) -> Option<usize> {
        let name = format!("{}.zip", self.rom_set.as_deref()?);
        self.files
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(&name))
    }

    pub(crate) fn validate_sources(&self) -> io::Result<()> {
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(invalid("expected one table and up to 511 assets"));
        }
        if let Some(id) = &self.rom_set
            && (id.is_empty()
                || id.len() > 64
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        {
            return Err(invalid("invalid ROM set identifier"));
        }
        let mut names = HashSet::new();
        let mut total = 0;
        for (index, file) in self.files.iter().enumerate() {
            if !valid_filename(&file.name) || !names.insert(file.name.to_lowercase()) {
                return Err(invalid("unsafe or duplicate file name"));
            }
            let extension = Path::new(&file.name)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if (index == 0) != (extension == "vpx") || extension == "vpw" {
                return Err(invalid("expected one VPX first, followed by assets"));
            }
            if extension == "zip" && (self.rom_index() != Some(index) || file.original_size < 4) {
                return Err(invalid("only the declared ROM set ZIP may be embedded"));
            }
            if file.original_size > MAX_FILE_BYTES || (index == 0 && file.original_size == 0) {
                return Err(invalid("invalid uncompressed file size"));
            }
            total += file.original_size;
            if total > MAX_TOTAL_BYTES {
                return Err(invalid("package exceeds uncompressed size limit"));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_payloads(&self, manifest_offset: u64) -> io::Result<()> {
        self.validate_sources()?;
        let mut end = HEADER.len() as u64;
        for file in &self.files {
            if file.compressed_size > MAX_FILE_BYTES + (16 << 20)
                || file.sha256.len() != 64
                || !file
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(invalid("invalid compressed size or SHA-256"));
            }
            end += file.compressed_size;
        }
        if end != manifest_offset {
            return Err(invalid("payload lengths do not match package size"));
        }
        Ok(())
    }
}

#[cfg(feature = "encode")]
pub(crate) fn write_index(index: &impl Serialize, output: &mut impl io::Write) -> io::Result<()> {
    let bytes = serde_json::to_vec(index)?;
    if bytes.len() > MAX_MANIFEST_BYTES as usize {
        return Err(invalid("manifest too large"));
    }
    output.write_all(&bytes)?;
    output.write_all(&(bytes.len() as u32).to_le_bytes())?;
    output.write_all(&Sha256::digest(bytes))
}

pub(crate) fn read_index(
    input: &mut (impl Read + Seek),
) -> io::Result<(Manifest, Option<crate::BundleIndex>)> {
    input.rewind()?;
    let mut header = [0; HEADER.len()];
    input.read_exact(&mut header)?;
    if header != *HEADER && header != *crate::bundle::HEADER {
        return Err(invalid("unknown package format or version"));
    }

    let footer_offset = input.seek(SeekFrom::End(-(FOOTER_BYTES as i64)))?;
    let mut length = [0; 4];
    let mut checksum = [0; 32];
    input.read_exact(&mut length)?;
    input.read_exact(&mut checksum)?;
    let length = u32::from_le_bytes(length);
    if length > MAX_MANIFEST_BYTES || u64::from(length) + HEADER.len() as u64 > footer_offset {
        return Err(invalid("invalid manifest length"));
    }
    let manifest_offset = footer_offset - u64::from(length);
    input.seek(SeekFrom::Start(manifest_offset))?;
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    if Sha256::digest(&bytes)[..] != checksum {
        return Err(invalid("manifest checksum mismatch"));
    }
    if header == *crate::bundle::HEADER {
        let index: crate::BundleIndex = serde_json::from_slice(&bytes)?;
        return Ok((index.validate(manifest_offset)?, Some(index)));
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    manifest.validate_payloads(manifest_offset)?;
    if manifest.files.iter().any(|file| file.compressed_size == 0) {
        return Err(invalid("empty compressed frame"));
    }
    Ok((manifest, None))
}

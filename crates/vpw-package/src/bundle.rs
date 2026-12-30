//! VPB v1 wire types. Normalize only after checking every redundant field.
use crate::format::invalid;
use crate::{Entry, Manifest};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub(crate) const HEADER: &[u8; 8] = b"VPB\x1a\x01\0\0\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    Stored,
    Zstd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Table,
    Firmware,
    Backglass,
    Profile,
    Preview,
    Media,
    Asset,
}

impl FileRole {
    pub(crate) fn for_name(name: &str) -> io::Result<Self> {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "launcher.json" => return Ok(Self::Profile),
            "launcher.jpg" => return Ok(Self::Preview),
            "media.json" | "pinup.pupzip" | "display.dmdpack" | "companions.bin" => {
                return Ok(Self::Media);
            }
            _ => {}
        }
        match Path::new(&lower).extension().and_then(|s| s.to_str()) {
            Some("vpx") => Ok(Self::Table),
            Some("zip") => Ok(Self::Firmware),
            Some("directb2s") => Ok(Self::Backglass),
            Some("vpw" | "vpb") => Err(invalid("nested packages are not supported")),
            _ => Ok(Self::Asset),
        }
    }
}

/// Describes the caller's selection. The table loader validates it against the script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Firmware {
    Undeclared {},
    Embedded { set: String },
    Missing { set: String },
}

impl Firmware {
    pub(crate) fn from_manifest(manifest: &Manifest) -> Self {
        match manifest.rom_set.clone() {
            None => Self::Undeclared {},
            Some(set) if manifest.rom_index().is_some() => Self::Embedded { set },
            Some(set) => Self::Missing { set },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleFile {
    pub path: String,
    pub role: FileRole,
    pub codec: Codec,
    pub offset: u64,
    pub stored_size: u64,
    pub original_size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleIndex {
    pub firmware: Firmware,
    pub files: Vec<BundleFile>,
}

impl BundleIndex {
    pub(crate) fn validate_roles(&self) -> io::Result<()> {
        let mut has_media = false;
        let mut has_descriptor = false;
        for file in &self.files {
            if file.role == FileRole::Media {
                has_media = true;
                if file.codec != Codec::Stored {
                    return Err(invalid("media must support direct range reads"));
                }
                has_descriptor |= file.path == "media.json";
            }
        }
        if has_media && !has_descriptor {
            return Err(invalid("missing media descriptor"));
        }
        if self
            .files
            .iter()
            .filter(|file| file.role == FileRole::Backglass)
            .count()
            > 1
        {
            return Err(invalid("ambiguous DirectB2S companion"));
        }
        Ok(())
    }

    pub(crate) fn validate(&self, index_offset: u64) -> io::Result<Manifest> {
        self.validate_roles()?;
        let rom_set = match &self.firmware {
            Firmware::Undeclared {} => None,
            Firmware::Embedded { set } | Firmware::Missing { set } => Some(set.clone()),
        };
        let mut offset = HEADER.len() as u64;
        let mut files = Vec::new();
        for file in &self.files {
            if file.offset != offset || file.role != FileRole::for_name(&file.path)? {
                return Err(invalid("bundle entry offset or role mismatch"));
            }
            if (file.codec == Codec::Stored && file.stored_size != file.original_size)
                || (file.codec == Codec::Zstd && file.stored_size == 0)
            {
                return Err(invalid("invalid payload size for codec"));
            }
            offset = offset
                .checked_add(file.stored_size)
                .ok_or_else(|| invalid("payload offset overflow"))?;
            files.push(Entry {
                name: file.path.clone(),
                original_size: file.original_size,
                compressed_size: file.stored_size,
                sha256: file.sha256.clone(),
            });
        }
        let manifest = Manifest { rom_set, files };
        manifest.validate_payloads(index_offset)?;
        if Firmware::from_manifest(&manifest) != self.firmware {
            return Err(invalid("firmware status does not match bundle contents"));
        }
        Ok(manifest)
    }
}

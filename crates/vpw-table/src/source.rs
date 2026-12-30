//! Normalize one container layer. Keep raw VPX slices borrowed.
use crate::RomRequirement;
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek};
use std::path::Path;
use vpw_package::{Package, is_package};

/// Read companion art for gameplay and the baked preview. Library scans
/// can inspect the table summary without decoding the backglass.
pub fn embedded_backglass(bytes: &[u8]) -> io::Result<Option<Vec<u8>>> {
    if !is_package(bytes) {
        return Ok(None);
    }
    let mut package = Package::open(Cursor::new(bytes))?;
    let files = &package.manifest().files;
    let mut candidates = files
        .iter()
        .enumerate()
        .filter(|(_, file)| file.name.to_ascii_lowercase().ends_with(".directb2s"));
    let Some((index, file)) = candidates.next() else {
        return Ok(None);
    };
    if candidates.next().is_some() || file.original_size > 64 << 20 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ambiguous or oversized DirectB2S companion",
        ));
    }
    package.read_entry(index).map(Some)
}

/// A verified ZIP scoped to this table. It never enters the global ROM registry.
pub struct EmbeddedRom {
    pub set: String,
    pub sha256: String,
    bytes: Vec<u8>,
}

impl EmbeddedRom {
    pub fn read(&self, set: &str) -> Option<Vec<u8>> {
        self.set
            .eq_ignore_ascii_case(set)
            .then(|| self.bytes.clone())
    }
}

pub(crate) struct TableInput<'a> {
    pub artwork: crate::launcher::artwork::Artwork,
    pub bytes: Cow<'a, [u8]>,
    pub rom: Option<EmbeddedRom>,
}

impl<'a> TableInput<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> io::Result<Self> {
        if is_package(bytes) {
            return Self::package(Package::open(Cursor::new(bytes))?);
        }
        Ok(Self {
            bytes: Cow::Borrowed(bytes),
            artwork: Default::default(),
            rom: None,
        })
    }

    pub fn from_path(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut prefix = [0; 4];
        file.read_exact(&mut prefix)?;
        if is_package(&prefix) {
            return Self::package(Package::open(file)?);
        }
        file.rewind()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Self {
            bytes: Cow::Owned(bytes),
            artwork: Default::default(),
            rom: None,
        })
    }

    fn package(mut package: Package<impl Read + Seek>) -> io::Result<Self> {
        let rom = if let Some(index) = package.manifest().rom_index() {
            let bytes = package.read_entry(index)?;
            if !bytes.starts_with(b"PK\x03\x04") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid embedded ROM ZIP",
                ));
            }
            let manifest = package.manifest();
            Some(EmbeddedRom {
                set: manifest
                    .rom_set
                    .clone()
                    .expect("a ROM index requires a set"),
                sha256: manifest.files[index].sha256.clone(),
                bytes,
            })
        } else {
            None
        };
        Ok(Self {
            bytes: Cow::Owned(package.read_table()?),
            artwork: crate::launcher::artwork::read(&mut package).unwrap_or_default(),
            rom,
        })
    }

    /// Never silently replace a different board's firmware with the packaged ZIP.
    pub fn requirement(&self, script: &str) -> io::Result<RomRequirement> {
        let detected = crate::rom::detect(script);
        let Some(rom) = &self.rom else {
            return Ok(detected);
        };
        detected.with_embedded_set(&rom.set)
    }
}

impl RomRequirement {
    /// The browser can page a verified firmware range separately from the VPX.
    pub fn with_embedded_set(&self, set: &str) -> io::Result<Self> {
        let matches = match self {
            RomRequirement::Required {
                game_name,
                alternates,
            } => {
                game_name.eq_ignore_ascii_case(set)
                    || vpw_spike1::find(game_name)
                        .and_then(vpw_spike1::Game::compatible_parent)
                        .is_some_and(|parent| parent.eq_ignore_ascii_case(set))
                    || alternates.iter().any(|name| name.eq_ignore_ascii_case(set))
                    || (game_name.eq_ignore_ascii_case("tom_14hb")
                        && set.eq_ignore_ascii_case("tom_13"))
            }
            RomRequirement::RequiredUnknown => true,
            RomRequirement::NotNeeded => false,
        };
        if !matches {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("embedded ROM {set} does not match the table script"),
            ));
        }
        Ok(RomRequirement::Required {
            game_name: set.to_owned(),
            alternates: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_spike_firmware_uses_only_the_documented_parent() {
        for (requested, parent) in [("primus_103", "primus_104"), ("pabst_101", "pabst_102")] {
            let input = TableInput {
                bytes: Cow::Borrowed(&[]),
                artwork: Default::default(),
                rom: Some(EmbeddedRom {
                    set: parent.into(),
                    sha256: String::new(),
                    bytes: vec![],
                }),
            };
            let script = format!("Const cGameName = \"{requested}\"\nController.Run");
            assert_eq!(
                input.requirement(&script).unwrap().zip_file_name(),
                Some(format!("{parent}.zip"))
            );
            assert!(
                input
                    .requirement("cGameName = \"wnbjm_155\"\nController.Run")
                    .is_err()
            );
        }
    }

    #[test]
    fn script_alternatives_are_valid_but_unrelated_embedded_sets_are_rejected() {
        let input = TableInput {
            bytes: Cow::Borrowed(&[]),
            artwork: Default::default(),
            rom: Some(EmbeddedRom {
                set: "tz_94h".into(),
                sha256: String::new(),
                bytes: vec![1, 2, 3],
            }),
        };
        let script = "cGameName = \"tz_94ch\"\ncGameName = \"TZ_94H\"\nController.Run";
        let selected = input.requirement(script).unwrap();
        assert_eq!(selected.zip_file_name().as_deref(), Some("tz_94h.zip"));
        assert!(
            input
                .requirement("cGameName = \"other\"\nController.Run")
                .is_err()
        );
        assert!(input.requirement("Option Explicit").is_err());
    }
}

//! Test-only access to local data. The development server uses the same
//! alias file. Only an absent fixture may skip a test, never a corrupt package.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use vpw_package::Package;

fn debug_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/debug-assets")
}

fn table_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("VPW_F14_TABLE") {
        return Some(path.into());
    }
    let dir = debug_dir();
    let index = dir.join("packages.json");
    if index.is_file() {
        let aliases: BTreeMap<String, PathBuf> =
            serde_json::from_reader(File::open(index).unwrap()).expect("invalid package aliases");
        if let Some(path) = aliases.get("f14") {
            return Some(dir.join(path));
        }
    }
    ["f14.vpb", "f14.vpw", "f14.vpx"]
        .map(|name| dir.join(name))
        .into_iter()
        .find(|path| path.is_file())
}

fn package(path: &Path) -> Option<Package<File>> {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vpb") || ext.eq_ignore_ascii_case("vpw"))
        .then(|| {
            Package::open(File::open(path).expect("missing configured F-14 package"))
                .expect("invalid F-14 package")
        })
}

pub fn f14_bytes() -> Option<Vec<u8>> {
    let path = table_path()?;
    Some(match package(&path) {
        Some(mut archive) => archive.read_table().expect("damaged F-14 table"),
        None => fs::read(path).expect("could not read the configured F-14 table"),
    })
}

pub fn f14_rom(set: &str) -> Option<Vec<u8>> {
    if !set.eq_ignore_ascii_case("f14_l1") {
        return None;
    }
    if let Some(path) = table_path()
        && let Some(mut archive) = package(&path)
        && let Some(index) = archive.manifest().rom_index()
    {
        assert!(
            archive
                .manifest()
                .rom_set
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(set))
        );
        return Some(archive.read_entry(index).expect("damaged F-14 firmware"));
    }
    let dir = std::env::var_os("VPW_ROMS")
        .map(PathBuf::from)
        .unwrap_or_else(|| debug_dir().join("roms"));
    let path = dir.join("f14_l1.zip");
    path.is_file()
        .then(|| fs::read(path).expect("could not read the F-14 firmware"))
}

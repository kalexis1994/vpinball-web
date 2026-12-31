//! Read optional launcher companions without decoding the VPX or firmware.
pub mod artwork;
pub mod catalog;
use image::{ImageDecoder, codecs::jpeg::JpegDecoder};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use vpw_package::Package;

#[derive(Deserialize, Serialize)]
pub struct Machine {
    name: String,
    #[serde(default)]
    manufacturer: String,
    #[serde(default)]
    year: u16,
    #[serde(default)]
    players: u8,
    #[serde(default)]
    designers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    schema: u8,
    table_sha256: String,
    machine: Machine,
}

pub struct Card {
    pub machine: Machine,
    pub photo: Option<Vec<u8>>,
}

pub fn read(bytes: &[u8]) -> Option<Card> {
    if !vpw_package::is_package(bytes) {
        return None;
    }
    let mut package = Package::open(Cursor::new(bytes)).ok()?;
    read_package(&mut package)
}

/// Read the small launcher entries directly from a seekable bundle.
pub fn read_package<R: std::io::Read + std::io::Seek>(package: &mut Package<R>) -> Option<Card> {
    let mut read_asset = |name: &str, limit| {
        let index = package.manifest().files.iter().position(|file| {
            file.name.eq_ignore_ascii_case(name)
                && file.original_size <= limit
                && file.compressed_size <= limit
        })?;
        package.read_entry(index).ok()
    };
    let profile: Profile = serde_json::from_slice(&read_asset("launcher.json", 65536)?).ok()?;
    let photo = read_asset("launcher.jpg", 1024 * 1024).filter(|data| {
        JpegDecoder::new(Cursor::new(data)).is_ok_and(|decoder| decoder.dimensions() == (960, 540))
    });
    let machine = profile.machine;
    if !matches!(profile.schema, 1 | 2)
        || profile.table_sha256 != package.manifest().files[0].sha256
        || machine.name.is_empty()
        || machine.name.len() > 160
        || machine.manufacturer.len() > 100
    {
        return None;
    }
    Some(Card { machine, photo })
}

//! Only reviewed edition hashes and mappings ship with the player. Donor pixels
//! come from a local VPX whose digest is independently checked before decoding.
use super::artwork::{Artwork, Mapping, Source, Surface, texture};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Cursor},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Edition {
    sha256: String,
    size: u64,
    artwork: String,
    machine: Value,
    edition: Value,
    references: Value,
    donor: Option<String>,
    panels: BTreeMap<Surface, Mapping>,
}

static EDITIONS: LazyLock<Vec<Edition>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/editions.json")))
        .expect("checked edition catalog")
});

fn lookup(hash: &str) -> Option<&'static Edition> {
    EDITIONS.iter().find(|e| e.sha256 == hash)
}

pub fn reviewed_digest(bytes: &[u8]) -> Option<String> {
    if !EDITIONS.iter().any(|e| e.size == bytes.len() as u64) {
        return None;
    }
    let hash = vpw_package::table_digest(bytes);
    lookup(&hash).map(|e| e.sha256.clone())
}

pub(crate) fn local(bytes: &[u8]) -> Artwork {
    let panels = reviewed_digest(bytes)
        .and_then(|key| lookup(&key))
        .filter(|edition| edition.donor.is_none())
        .map(|edition| edition.panels.clone())
        .unwrap_or_default();
    Artwork {
        panels,
        ..Default::default()
    }
}

pub fn donor(hash: &str) -> Option<&'static str> {
    lookup(hash)?.donor.as_deref()
}

/// Called by both native conversion and the browser's isolated export worker.
/// A missing donor is an explicit house-style fallback. A different edition
/// cannot impersonate the curated donor even if it has the same filename.
pub fn export(hash: &str, donor_bytes: Option<&[u8]>) -> io::Result<BTreeMap<String, Vec<u8>>> {
    let entry = lookup(hash).ok_or_else(|| io::Error::other("Unknown cabinet edition"))?;
    let mut output = BTreeMap::new();
    let mut profile = json!({
        "schema": 2,
        "tableSha256": hash,
        "machine": entry.machine,
        "edition": entry.edition,
        "references": entry.references,
        "artwork": entry.artwork,
    });
    let mut panels = entry.panels.clone();
    if let Some(required) = entry.donor.as_deref() {
        panels.clear();
        if let Some(bytes) = donor_bytes {
            let input = crate::source::TableInput::from_bytes(bytes)?;
            if reviewed_digest(&input.bytes).as_deref() != Some(required) {
                return Err(io::Error::other("Cabinet artwork edition mismatch"));
            }
            let donor =
                lookup(required).ok_or_else(|| io::Error::other("Unknown artwork source"))?;
            let table = vpin::vpx::from_bytes(&input.bytes)?;
            let required_images = table.images.into_iter().filter(|image| {
                entry.panels.values().any(|mapping| {
                    matches!(&mapping.source, Source::Vpx { name } if name.eq_ignore_ascii_case(&image.name))
                })
            });
            let images = crate::geometry::images(required_images);
            let mut previous = None;
            for (&surface, mapping) in &entry.panels {
                let Source::Vpx { name } = &mapping.source else {
                    continue;
                };
                if previous.as_ref().is_none_or(|(key, _)| *key != name) {
                    previous = texture(&images, name).map(|image| (name, image));
                }
                let Some(pixels) = previous
                    .as_ref()
                    .and_then(|(_, src)| mapping.resolve(surface, src))
                else {
                    continue;
                };
                let id = format!(
                    "panel-{}.png",
                    serde_json::to_value(surface)?.as_str().unwrap()
                );
                let mut png = Cursor::new(Vec::new());
                pixels
                    .write_to(&mut png, image::ImageFormat::Png)
                    .map_err(io::Error::other)?;
                if png.position() > 16 << 20 {
                    continue;
                }
                output.insert(id.clone(), png.into_inner());
                panels.insert(surface, Mapping::embedded(id));
            }
            profile["attribution"] = json!({
                "machine": donor.machine["name"],
                "edition": donor.edition,
                "origin": "user-supplied",
                "references": donor.references,
            });
        }
        if panels.len() != entry.panels.len() {
            profile["fallback"] = json!("house");
        }
    }
    profile["panels"] = serde_json::to_value(panels)?;
    output.insert("launcher.json".into(), serde_json::to_vec(&profile)?);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_profiles_are_portable_and_bound_to_distinct_editions() {
        let mut unique = std::collections::HashSet::new();
        for entry in EDITIONS.iter() {
            assert!(unique.insert(&entry.sha256));
            let files = export(&entry.sha256, None).unwrap();
            let json: Value = serde_json::from_slice(&files["launcher.json"]).unwrap();
            assert_eq!(json["tableSha256"], entry.sha256);
            assert_eq!(json["fallback"] == "house", entry.donor.is_some());
            assert!(!json.to_string().contains(".vpw"));
            serde_json::from_value::<super::super::Machine>(json["machine"].clone()).unwrap();
            if let Some(key) = &entry.donor {
                assert!(lookup(key).unwrap().donor.is_none());
                assert!(export(&entry.sha256, Some(b"wrong edition")).is_err());
            }
        }
        assert!(unique.len() >= 46);
    }
}

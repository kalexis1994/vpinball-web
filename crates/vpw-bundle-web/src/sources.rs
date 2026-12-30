//! Expand a package as verified streams. Keep only the active decoder alive.
use crate::{blob::BlobReader, error};
use std::{
    cell::Cell,
    io::{self, Read},
    rc::Rc,
};
use vpw_package::{BundleEncoder, EntryDecoder, FileRole, Package};
use wasm_bindgen::JsValue;
use web_sys::Blob;

type Reader = Box<dyn Read>;

pub fn encoder(
    names: Vec<String>,
    blobs: Vec<Blob>,
    rom_set: Option<String>,
    counter: &Rc<Cell<u64>>,
) -> Result<BundleEncoder<Reader>, JsValue> {
    if names.len() != blobs.len() {
        return Err(error("Missing bundle sources"));
    }
    let mut sources: Vec<(String, u64, Reader)> = Vec::new();
    let mut firmware = rom_set;
    let override_glass = names
        .iter()
        .skip(1)
        .any(|n| n.to_ascii_lowercase().ends_with(".directb2s"));
    for (name, blob) in names.into_iter().zip(blobs) {
        let size = blob.size() as u64;
        let lower = name.to_ascii_lowercase();
        if sources.is_empty() && lower.ends_with(".vpb") {
            // Export progress is measured in original bytes. Count decoded
            // payloads below, excluding index seeks and compressed reads.
            let reader = BlobReader::new(blob, &Rc::default())?;
            let package = Package::open(reader.clone()).map_err(error)?;
            let bundle = package
                .bundle_index()
                .ok_or_else(|| error("Expected a VPB bundle"))?;
            if package.manifest().rom_index().is_some() {
                firmware = package.manifest().rom_set.clone();
            }
            for (index, file) in bundle.files.iter().enumerate() {
                if override_glass && file.role == FileRole::Backglass {
                    continue;
                }
                let entry = LazyEntry {
                    source: reader.clone(),
                    decoded: counter.clone(),
                    index,
                    decoder: None,
                };
                sources.push((file.path.clone(), file.original_size, Box::new(entry)));
            }
        } else {
            let reader = BlobReader::new(blob, counter)?;
            sources.push((name, size, Box::new(reader)));
        }
    }
    BundleEncoder::new(sources, firmware).map_err(error)
}

struct LazyEntry {
    source: BlobReader,
    decoded: Rc<Cell<u64>>,
    index: usize,
    decoder: Option<EntryDecoder<BlobReader>>,
}

impl Read for LazyEntry {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.decoder.is_none() {
            self.decoder = Some(Package::open(self.source.clone())?.into_entry(self.index)?);
        }
        let count = self.decoder.as_mut().unwrap().read(out)?;
        self.decoded.set(self.decoded.get() + count as u64);
        Ok(count)
    }
}

//! Lazily loaded VPB worker bindings. No game or UI code is linked here.
#![cfg(target_arch = "wasm32")]

mod blob;
mod sources;

use blob::BlobReader;
use std::cell::Cell;
use std::io::Read;
use std::rc::Rc;
use vpw_package::{BundleEncoder, CHUNK_BYTES, EntryDecoder, Package};
use wasm_bindgen::prelude::*;
use web_sys::Blob;

fn error(e: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&e.to_string()).into()
}

enum Operation {
    Export(BundleEncoder<Box<dyn Read>>),
    Extract(EntryDecoder<BlobReader>),
}

#[wasm_bindgen]
pub struct BundleJob {
    operation: Option<Operation>,
    bytes_read: Rc<Cell<u64>>,
    index: Option<String>,
    footer: Option<Vec<u8>>,
}

#[wasm_bindgen]
impl BundleJob {
    #[wasm_bindgen(js_name = startExport)]
    pub fn start_export(
        names: Vec<String>,
        blobs: Vec<Blob>,
        rom_set: Option<String>,
    ) -> Result<Self, JsValue> {
        let bytes_read = Rc::default();
        let encoder = sources::encoder(names, blobs, rom_set, &bytes_read)?;
        Ok(Self {
            operation: Some(Operation::Export(encoder)),
            bytes_read,
            index: None,
            footer: None,
        })
    }

    /// Omitting the entry requests only the header, footer and index.
    #[wasm_bindgen(js_name = openBundle)]
    pub fn open_bundle(blob: Blob, entry: Option<u32>) -> Result<Self, JsValue> {
        let bytes_read = Rc::default();
        let package = Package::open(BlobReader::new(blob, &bytes_read)?).map_err(error)?;
        let index = package
            .bundle_index()
            .ok_or_else(|| error("Expected a VPB bundle"))?;
        let footer = if entry.is_none()
            && index.files.iter().any(|f| {
                matches!(
                    f.role,
                    vpw_package::FileRole::Firmware | vpw_package::FileRole::Media
                )
            }) {
            Some(index.player_footer().map_err(error)?)
        } else {
            None
        };
        let index = serde_json::to_string(index).map_err(error)?;
        let operation = match entry {
            Some(i) => Some(Operation::Extract(
                package.into_entry(i as usize).map_err(error)?,
            )),
            None => None,
        };
        Ok(Self {
            operation,
            bytes_read,
            index: Some(index),
            footer,
        })
    }

    #[wasm_bindgen(js_name = readBytes)]
    pub fn read_bytes(&self) -> f64 {
        self.bytes_read.get() as f64
    }

    pub fn index(&self) -> Option<String> {
        self.index.clone()
    }

    pub fn footer(&mut self) -> Option<Vec<u8>> {
        self.footer.take()
    }

    /// Return one transferable buffer. The next call waits for the sink's acknowledgement.
    pub fn pull(&mut self) -> Result<Option<Vec<u8>>, JsValue> {
        match self.operation.take() {
            None => Ok(None),
            Some(Operation::Export(mut encoder)) => {
                if let Some(chunk) = encoder.next_chunk().map_err(error)? {
                    self.operation = Some(Operation::Export(encoder));
                    return Ok(Some(chunk));
                }
                let mut tail = Vec::new();
                let index = encoder.finish(&mut tail).map_err(error)?;
                self.index = Some(serde_json::to_string(&index).map_err(error)?);
                Ok(Some(tail))
            }
            Some(Operation::Extract(mut decoder)) => {
                let mut chunk = vec![0; CHUNK_BYTES];
                let count = decoder.read(&mut chunk).map_err(error)?;
                if count == 0 {
                    return Ok(None);
                }
                chunk.truncate(count);
                self.operation = Some(Operation::Extract(decoder));
                Ok(Some(chunk))
            }
        }
    }
}

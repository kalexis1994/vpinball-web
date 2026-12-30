//! This adapter runs only in a dedicated worker. The Blob stays outside WASM.
use js_sys::Uint8Array;
use std::cell::Cell;
use std::io::{self, Read, Seek, SeekFrom};
use std::rc::Rc;
use web_sys::{Blob, FileReaderSync};

#[derive(Clone)]
pub struct BlobReader {
    blob: Blob,
    reader: FileReaderSync,
    position: u64,
    bytes_read: Rc<Cell<u64>>,
}

impl BlobReader {
    pub fn new(blob: Blob, bytes_read: &Rc<Cell<u64>>) -> Result<Self, wasm_bindgen::JsValue> {
        Ok(Self {
            blob,
            reader: FileReaderSync::new()?,
            position: 0,
            bytes_read: bytes_read.clone(),
        })
    }
}

impl Seek for BlobReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => (self.blob.size() as u64).checked_add_signed(offset),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl Read for BlobReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = (self.blob.size() as u64)
            .saturating_sub(self.position)
            .min(buffer.len().min(vpw_package::CHUNK_BYTES) as u64);
        if count == 0 {
            return Ok(0);
        }
        let end = self.position + count;
        let range = self
            .blob
            .slice_with_f64_and_f64(self.position as f64, end as f64)
            .map_err(|_| io::Error::other("Cannot slice the bundle source"))?;
        let data = self
            .reader
            .read_as_array_buffer(&range)
            .map_err(|_| io::Error::other("Cannot read the bundle source"))?;
        if data.byte_length() as u64 != count {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Uint8Array::new(&data).copy_to(&mut buffer[..count as usize]);
        // Release the backing store before the next synchronous read. Older
        // browsers without transfer() reclaim it through normal collection.
        let _ = data.transfer_with_length(0);
        self.position = end;
        self.bytes_read.set(self.bytes_read.get() + count);
        Ok(count as usize)
    }
}

//! Keep external firmware in browser storage. ZIP and SPIKE file reads are
//! synchronous on the guest thread, so workers can page a Blob on demand.
//! On the main thread the original Uint8Array stays outside linear memory.
use js_sys::Uint8Array;
use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use web_sys::{Blob, FileReaderSync};

const BLOCK: u32 = 128 * 1024;
const BLOCKS: usize = 16;

#[derive(Clone)]
pub enum Source {
    Bytes(Uint8Array),
    Blob(Blob, FileReaderSync),
}

impl Source {
    fn size(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.length().into(),
            Self::Blob(blob, _) => blob.size() as u64,
        }
    }

    pub fn reader(&self) -> Reader {
        Reader {
            source: self.clone(),
            position: 0,
            length: self.size(),
            blocks: VecDeque::new(),
        }
    }
}

pub struct Reader {
    source: Source,
    position: u64,
    length: u64,
    // ZIP metadata and samples from several audio streams interleave.
    blocks: VecDeque<(u32, Uint8Array)>,
}

impl Seek for Reader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self
            .length
            .saturating_sub(self.position)
            .min(out.len() as u64) as u32;
        if count == 0 {
            return Ok(0);
        }
        let (chunk, offset) = match &self.source {
            Source::Bytes(bytes) => (bytes, self.position as u32),
            Source::Blob(blob, reader) => {
                let index = (self.position / u64::from(BLOCK)) as u32;
                let start = u64::from(index) * u64::from(BLOCK);
                if let Some(i) = self.blocks.iter().position(|(key, _)| *key == index) {
                    let block = self.blocks.remove(i).unwrap();
                    self.blocks.push_front(block);
                } else {
                    let end = (start + u64::from(BLOCK)).min(self.length);
                    let slice = blob
                        .slice_with_f64_and_f64(start as f64, end as f64)
                        .map_err(|_| io::Error::other("Could not slice the ROM file"))?;
                    let buffer = reader
                        .read_as_array_buffer(&slice)
                        .map_err(|_| io::Error::other("Could not read the ROM file"))?;
                    if u64::from(buffer.byte_length()) != end - start {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    self.blocks.truncate(BLOCKS - 1);
                    self.blocks.push_front((index, Uint8Array::new(&buffer)));
                }
                (&self.blocks[0].1, (self.position - start) as u32)
            }
        };
        let count = count.min(chunk.length().saturating_sub(offset));
        chunk
            .subarray(offset, offset + count)
            .copy_to(&mut out[..count as usize]);
        self.position += u64::from(count);
        Ok(count as usize)
    }
}

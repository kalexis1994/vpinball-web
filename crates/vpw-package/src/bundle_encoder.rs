//! A pull-based writer. A slow destination can wait between calls without buffering a file.
use crate::bundle::HEADER;
use crate::format::{MAX_FILES, invalid, write_index};
use crate::{BundleFile, BundleIndex, Codec, Entry, FileRole, Firmware, Manifest};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use zstd::stream::write::Encoder;

pub const CHUNK_BYTES: usize = 1 << 20;

pub struct BundleEncoder<R> {
    sources: std::vec::IntoIter<R>,
    file_index: usize,
    index: BundleIndex,
    current: Option<Payload<R>>,
    buffer: Vec<u8>,
    header_sent: bool,
    offset: u64,
}

struct Payload<R> {
    source: R,
    compressor: Option<Encoder<'static, Vec<u8>>>,
    hasher: Sha256,
    remaining: u64,
}

impl<R: Read> BundleEncoder<R> {
    /// Supply the original basenames, exact lengths and readers in table-first order.
    pub fn new(files: Vec<(String, u64, R)>, rom_set: Option<String>) -> io::Result<Self> {
        if files.len() > MAX_FILES {
            return Err(invalid("too many assets"));
        }
        let (entries, sources): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|(name, original_size, source)| {
                (
                    Entry {
                        name,
                        original_size,
                        compressed_size: 0,
                        sha256: String::new(),
                    },
                    source,
                )
            })
            .unzip();
        let manifest = Manifest {
            rom_set,
            files: entries,
        };
        manifest.validate_sources()?;
        let firmware = Firmware::from_manifest(&manifest);
        let mut files = Vec::new();
        for entry in manifest.files {
            let role = FileRole::for_name(&entry.name)?;
            files.push(BundleFile {
                path: entry.name,
                role,
                codec: match role {
                    FileRole::Firmware | FileRole::Preview | FileRole::Media => Codec::Stored,
                    _ => Codec::Zstd,
                },
                offset: 0,
                original_size: entry.original_size,
                stored_size: 0,
                sha256: String::new(),
            });
        }
        let index = BundleIndex { firmware, files };
        index.validate_roles()?;
        Ok(Self {
            sources: sources.into_iter(),
            file_index: 0,
            index,
            current: None,
            buffer: vec![0; CHUNK_BYTES],
            header_sent: false,
            offset: HEADER.len() as u64,
        })
    }

    /// Each call consumes at most one input chunk. Empty compressed output is valid.
    /// After an error discard the encoder and all provisional output.
    pub fn next_chunk(&mut self) -> io::Result<Option<Vec<u8>>> {
        if !self.header_sent {
            self.header_sent = true;
            return Ok(Some(HEADER.to_vec()));
        }
        let Some(file) = self.index.files.get_mut(self.file_index) else {
            return Ok(None);
        };
        if self.current.is_none() {
            file.offset = self.offset;
            let compressor = if file.codec == Codec::Zstd {
                let mut encoder =
                    Encoder::new(Vec::new(), if cfg!(target_arch = "wasm32") { 3 } else { 6 })?;
                encoder.window_log(21)?;
                Some(encoder)
            } else {
                None
            };
            self.current = Some(Payload {
                source: self
                    .sources
                    .next()
                    .ok_or_else(|| invalid("missing file reader"))?,
                compressor,
                hasher: Sha256::new(),
                remaining: file.original_size,
            });
        }
        let payload = self.current.as_mut().unwrap();
        let count = payload.remaining.min(CHUNK_BYTES as u64) as usize;
        let input = &mut self.buffer[..count];
        payload.source.read_exact(input)?;
        if file.role == FileRole::Firmware
            && payload.remaining == file.original_size
            && !input.starts_with(b"PK\x03\x04")
        {
            return Err(invalid("expected a nonempty ROM ZIP"));
        }
        payload.hasher.update(&*input);
        payload.remaining -= count as u64;
        let bytes = if let Some(encoder) = &mut payload.compressor {
            encoder.write_all(input)?;
            if payload.remaining == 0 {
                payload.compressor.take().unwrap().finish()?
            } else {
                std::mem::take(encoder.get_mut())
            }
        } else {
            input.to_vec()
        };
        self.offset += bytes.len() as u64;
        file.stored_size += bytes.len() as u64;
        if payload.remaining == 0 {
            let mut done = self.current.take().unwrap();
            if done.source.read(&mut [0])? != 0 {
                return Err(invalid("file exceeds declared size"));
            }
            file.sha256 = hex::encode(done.hasher.finalize());
            self.file_index += 1;
        }
        Ok(Some(bytes))
    }

    /// Append the index only once all declared input has been consumed.
    pub fn finish(self, mut output: impl Write) -> io::Result<BundleIndex> {
        if !self.header_sent || self.file_index != self.index.files.len() {
            return Err(invalid("incomplete bundle"));
        }
        self.index.validate(self.offset)?;
        write_index(&self.index, &mut output)?;
        output.flush()?;
        Ok(self.index)
    }
}

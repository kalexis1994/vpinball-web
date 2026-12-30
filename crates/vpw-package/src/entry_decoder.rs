//! Decode a single indexed range. Only the final successful read commits its integrity.
use crate::{Codec, Entry, format::invalid};
use ruzstd::decoding::StreamingDecoder;
use sha2::{Digest, Sha256};
use std::io::{self, BufReader, Read, Take};

enum Payload<R: Read> {
    Stored(Take<R>),
    Zstd(Box<StreamingDecoder<BufReader<Take<R>>, ruzstd::decoding::FrameDecoder>>),
}

pub struct EntryDecoder<R: Read> {
    payload: Option<Payload<R>>,
    remaining: u64,
    digest: Sha256,
    expected: String,
    name: String,
}

impl<R: Read> EntryDecoder<R> {
    pub(crate) fn new(reader: R, entry: &Entry, codec: Codec) -> io::Result<Self> {
        let range = reader.take(entry.compressed_size);
        let payload = match codec {
            Codec::Stored => Payload::Stored(range),
            Codec::Zstd => {
                let frame = BufReader::with_capacity(128 << 10, range);
                let decoder = StreamingDecoder::new_with_max_window_size(frame, 16 << 20)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                Payload::Zstd(Box::new(decoder))
            }
        };
        Ok(Self {
            payload: Some(payload),
            remaining: entry.original_size,
            digest: Sha256::new(),
            expected: entry.sha256.clone(),
            name: entry.name.clone(),
        })
    }

    fn verify_end(&mut self) -> io::Result<()> {
        if self.remaining != 0 {
            return Err(invalid("file shorter than declared size"));
        }
        if let Some(Payload::Zstd(decoder)) = self.payload.take() {
            let (frame, state) = decoder.into_parts();
            if frame.get_ref().limit() != 0 || !frame.buffer().is_empty() {
                return Err(invalid("unexpected bytes after compressed frame"));
            }
            if let Some(expected) = state.get_checksum_from_data()
                && state.get_calculated_checksum() != Some(expected)
            {
                return Err(invalid("Zstandard checksum mismatch"));
            }
        }
        if hex::encode(self.digest.clone().finalize()) != self.expected {
            return Err(invalid(&format!("checksum mismatch for {}", self.name)));
        }
        Ok(())
    }
}

impl<R: Read> Read for EntryDecoder<R> {
    /// Read through EOF to verify the checksum. Discard any output on error.
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let count = match &mut self.payload {
            None => return Ok(0),
            Some(Payload::Stored(input)) => input.read(out)?,
            Some(Payload::Zstd(input)) => input.read(out)?,
        };
        if count == 0 {
            self.verify_end()?;
        } else {
            self.remaining = self
                .remaining
                .checked_sub(count as u64)
                .ok_or_else(|| invalid("file exceeds declared size"))?;
            self.digest.update(&out[..count]);
        }
        Ok(count)
    }
}

//! Streaming, lossless VPW table packages. ROM sets are external references.

mod format;

pub use format::{Entry, Manifest};
use format::{HEADER, MAX_FILES, invalid};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

fn copy_exact(mut input: impl Read, mut output: impl Write, expected: u64) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0; 65536];
    let mut remaining = expected;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or_else(|| invalid("file exceeds declared size"))?;
        hasher.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    if remaining != 0 {
        return Err(invalid("file shorter than declared size"));
    }
    Ok(hex::encode(hasher.finalize()))
}

fn source_entry(path: &Path) -> io::Result<Entry> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("expected a UTF-8 file name"))?;
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(invalid("expected a regular file"));
    }
    Ok(Entry {
        name: name.to_owned(),
        original_size: metadata.len(),
        compressed_size: 0,
        sha256: String::new(),
    })
}

/// Create a new package. Assets retain their basenames and input order.
pub fn pack(
    table: &Path,
    assets: &[PathBuf],
    rom_set: Option<String>,
    destination: &Path,
) -> io::Result<Manifest> {
    if assets.len() >= MAX_FILES {
        return Err(invalid("too many assets"));
    }
    let paths = std::iter::once(table).chain(assets.iter().map(PathBuf::as_path));
    let mut manifest = Manifest {
        rom_set,
        files: paths.clone().map(source_entry).collect::<io::Result<_>>()?,
    };
    manifest.validate_sources()?;
    let mut output = File::create_new(destination)?;
    let result = (|| {
        output.write_all(HEADER)?;
        for (path, entry) in paths.zip(&mut manifest.files) {
            let start = output.stream_position()?;
            let mut encoder = zstd::stream::write::Encoder::new(&mut output, 6)?;
            entry.sha256 = copy_exact(File::open(path)?, &mut encoder, entry.original_size)?;
            encoder.finish()?;
            entry.compressed_size = output.stream_position()? - start;
        }
        manifest.write(&mut output)?;
        output.flush()?;
        Ok(manifest)
    })();
    if result.is_err() {
        drop(output);
        let _ = fs::remove_file(destination);
    }
    result
}

pub struct Package<R> {
    reader: R,
    manifest: Manifest,
}

impl<R: Read + Seek> Package<R> {
    /// Validate the index without decompressing payloads.
    pub fn open(mut reader: R) -> io::Result<Self> {
        let manifest = Manifest::read(&mut reader)?;
        Ok(Self { reader, manifest })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn verify(&mut self) -> io::Result<()> {
        self.decode(|_| Ok(io::sink()))
    }

    /// Extract only into a new directory. Roll back files created by this call on error.
    pub fn unpack(&mut self, destination: &Path) -> io::Result<()> {
        fs::create_dir(destination)?;
        let mut created = Vec::new();
        let result = self.decode(|entry| {
            let path = destination.join(&entry.name);
            let output = File::create_new(&path)?;
            created.push(path);
            Ok(output)
        });
        if result.is_err() {
            for path in created {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_dir(destination);
        }
        result
    }

    fn decode<W: Write>(
        &mut self,
        mut output: impl FnMut(&Entry) -> io::Result<W>,
    ) -> io::Result<()> {
        self.reader.seek(SeekFrom::Start(HEADER.len() as u64))?;
        for entry in &self.manifest.files {
            let frame = BufReader::new((&mut self.reader).take(entry.compressed_size));
            let mut decoder = zstd::stream::read::Decoder::with_buffer(frame)?.single_frame();
            decoder.window_log_max(24)?;
            let mut writer = output(entry)?;
            let checksum = copy_exact(&mut decoder, &mut writer, entry.original_size)?;
            let frame = decoder.finish();
            // The decoder may have read past the frame into the buffered reader.
            if frame.get_ref().limit() != 0 || !frame.buffer().is_empty() {
                return Err(invalid("unexpected bytes after compressed frame"));
            }
            if checksum != entry.sha256 {
                return Err(invalid(&format!("checksum mismatch for {}", entry.name)));
            }
            writer.flush()?;
        }
        Ok(())
    }
}

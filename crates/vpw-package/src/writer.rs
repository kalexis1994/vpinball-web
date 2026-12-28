use crate::format::{HEADER, MAX_FILES, invalid};
use crate::{Entry, Manifest, copy_exact};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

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
    if let Some(index) = manifest.rom_index() {
        let mut signature = [0; 4];
        File::open(&assets[index - 1])?.read_exact(&mut signature)?;
        if &signature != b"PK\x03\x04" {
            return Err(invalid("expected a nonempty ROM ZIP"));
        }
    }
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

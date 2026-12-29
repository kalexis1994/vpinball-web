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
    let manifest = Manifest {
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
    write_package(destination, manifest, 0, paths, |output| {
        output.write_all(HEADER)
    })
}

/// Preserve every existing compressed frame, including embedded firmware.
/// The new manifest rejects duplicate names. Never overwrite the source.
pub fn append_assets(
    source: &Path,
    assets: &[PathBuf],
    destination: &Path,
) -> io::Result<Manifest> {
    let crate::Package {
        mut reader,
        mut manifest,
    } = crate::Package::open(File::open(source)?)?;
    let prefix = HEADER.len() as u64
        + manifest
            .files
            .iter()
            .map(|e| e.compressed_size)
            .sum::<u64>();
    let preserved_count = manifest.files.len();
    for asset in assets {
        let entry = source_entry(asset)?;
        if entry.name.to_ascii_lowercase().ends_with(".zip") {
            return Err(invalid("use pack to change embedded firmware"));
        }
        manifest.files.push(entry);
    }
    manifest.validate_sources()?;
    reader.rewind()?;
    write_package(
        destination,
        manifest,
        preserved_count,
        assets.iter().map(PathBuf::as_path),
        |output| {
            if io::copy(&mut reader.take(prefix), output)? != prefix {
                return Err(invalid("incomplete package prefix"));
            }
            Ok(())
        },
    )
}

fn write_package<'a>(
    destination: &Path,
    mut manifest: Manifest,
    preserved_count: usize,
    paths: impl Iterator<Item = &'a Path>,
    write_prefix: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<Manifest> {
    let mut output = File::create_new(destination)?;
    let result = (|| {
        write_prefix(&mut output)?;
        for (path, entry) in paths.zip(&mut manifest.files[preserved_count..]) {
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

//! Append payloads in source order and finish with a seekable index.
use crate::writer::{create_output, source_entry};
use crate::{BundleEncoder, BundleIndex, format};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Create a VPB without replacing an existing file. Remove failed writes.
pub fn pack_bundle(
    table: &Path,
    assets: &[PathBuf],
    rom_set: Option<String>,
    destination: &Path,
) -> io::Result<BundleIndex> {
    create_output(destination, |output| {
        write_bundle(table, assets, rom_set, output)
    })
}

/// Stream to a non-seekable destination. The caller must discard partial output on error.
pub fn write_bundle(
    table: &Path,
    assets: &[PathBuf],
    rom_set: Option<String>,
    mut output: impl Write,
) -> io::Result<BundleIndex> {
    if assets.len() >= format::MAX_FILES {
        return Err(format::invalid("too many assets"));
    }
    let sources = std::iter::once(table)
        .chain(assets.iter().map(PathBuf::as_path))
        .map(|path| {
            let entry = source_entry(path)?;
            Ok((
                entry.name,
                entry.original_size,
                FileSource { path, file: None },
            ))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut encoder = BundleEncoder::new(sources, rom_set)?;
    while let Some(bytes) = encoder.next_chunk()? {
        output.write_all(&bytes)?;
    }
    encoder.finish(output)
}

// Open just the active source, including when a bundle has hundreds of assets.
struct FileSource<'a> {
    path: &'a Path,
    file: Option<File>,
}

impl Read for FileSource<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let file = match &mut self.file {
            Some(file) => file,
            None => self.file.insert(File::open(self.path)?),
        };
        file.read(buffer)
    }
}

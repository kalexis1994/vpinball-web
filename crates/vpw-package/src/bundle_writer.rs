//! Append payloads in source order and finish with a seekable index.
use crate::bundle::HEADER;
use crate::writer::{create_output, source_manifest};
use crate::{BundleFile, BundleIndex, Codec, FileRole, Firmware, copy_exact, format};
use std::fs::File;
use std::io::{self, Write};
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
    output: impl Write,
) -> io::Result<BundleIndex> {
    let manifest = source_manifest(table, assets, rom_set)?;
    let firmware = Firmware::from_manifest(&manifest);
    let paths = std::iter::once(table).chain(assets.iter().map(PathBuf::as_path));
    let mut output = CountingWriter {
        inner: output,
        position: 0,
    };
    output.write_all(HEADER)?;
    let mut files = Vec::with_capacity(manifest.files.len());
    for (entry, path) in manifest.files.into_iter().zip(paths) {
        let role = FileRole::for_name(&entry.name)?;
        let offset = output.position;
        let input = File::open(path)?;
        let (codec, sha256) = match role {
            FileRole::Firmware | FileRole::Preview => (
                Codec::Stored,
                copy_exact(input, &mut output, entry.original_size)?,
            ),
            _ => {
                let mut encoder = zstd::stream::write::Encoder::new(&mut output, 6)?;
                let digest = copy_exact(input, &mut encoder, entry.original_size)?;
                encoder.finish()?;
                (Codec::Zstd, digest)
            }
        };
        files.push(BundleFile {
            path: entry.name,
            role,
            codec,
            offset,
            stored_size: output.position - offset,
            original_size: entry.original_size,
            sha256,
        });
    }
    let index = BundleIndex { firmware, files };
    index.validate(output.position)?;
    format::write_index(&index, &mut output)?;
    output.flush()?;
    Ok(index)
}

struct CountingWriter<W> {
    inner: W,
    position: u64,
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(bytes)?;
        self.position += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

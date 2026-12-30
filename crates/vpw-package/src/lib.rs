//! Streaming, lossless VPW packages and VPB bundles with optional embedded firmware.

mod bundle;
#[cfg(feature = "encode")]
mod bundle_encoder;
mod entry_decoder;
mod format;
#[cfg(feature = "encode")]
mod projection;
pub use bundle::{BundleFile, BundleIndex, Codec, FileRole, Firmware};
#[cfg(feature = "encode")]
pub use bundle_encoder::{BundleEncoder, CHUNK_BYTES};
pub use entry_decoder::EntryDecoder;
#[cfg(feature = "pack")]
mod bundle_writer;
#[cfg(feature = "pack")]
pub use bundle_writer::{pack_bundle, write_bundle};
#[cfg(feature = "pack")]
mod writer;

#[cfg(feature = "pack")]
pub use writer::{append_assets, pack};

pub use format::{Entry, Manifest};
use format::{HEADER, invalid};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Identity used by edition-specific artwork and the VPB index.
pub fn table_digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[cfg(feature = "pack")]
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

/// Sniff the signature separately from the version so unsupported versions
/// produce a package error instead of falling through to the VPX parser.
pub fn is_package(prefix: &[u8]) -> bool {
    prefix.starts_with(&HEADER[..4]) || prefix.starts_with(&bundle::HEADER[..4])
}

pub struct Package<R> {
    reader: R,
    manifest: Manifest,
    bundle: Option<BundleIndex>,
}

impl<R: Read + Seek> Package<R> {
    /// Validate the index without decompressing payloads.
    pub fn open(mut reader: R) -> io::Result<Self> {
        let (manifest, bundle) = format::read_index(&mut reader)?;
        Ok(Self {
            reader,
            manifest,
            bundle,
        })
    }

    /// VPB-specific layout. Legacy VPW files have only the common manifest.
    pub fn bundle_index(&self) -> Option<&BundleIndex> {
        self.bundle.as_ref()
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Decode only the primary VPX. Unused companion files stay compressed.
    pub fn read_table(&mut self) -> io::Result<Vec<u8>> {
        self.read_entry(0)
    }

    /// Read a verified file by its position in the validated manifest.
    pub fn read_entry(&mut self, index: usize) -> io::Result<Vec<u8>> {
        let entry = self
            .manifest
            .files
            .get(index)
            .ok_or_else(|| invalid("entry index out of bounds"))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(entry.original_size as usize)
            .map_err(io::Error::other)?;
        self.copy_entry(index, &mut bytes)?;
        Ok(bytes)
    }

    /// Stream one entry. Discard the output if verification fails.
    pub fn copy_entry(&mut self, index: usize, output: impl Write) -> io::Result<()> {
        self.seek_entry(index)?;
        self.decode_entry(index, output)
    }

    /// Own a single range so asynchronous consumers can pause between reads.
    pub fn into_entry(mut self, index: usize) -> io::Result<EntryDecoder<R>> {
        self.seek_entry(index)?;
        let codec = self.codec(index);
        EntryDecoder::new(self.reader, &self.manifest.files[index], codec)
    }

    fn codec(&self, index: usize) -> Codec {
        self.bundle
            .as_ref()
            .map_or(Codec::Zstd, |bundle| bundle.files[index].codec)
    }

    fn seek_entry(&mut self, index: usize) -> io::Result<()> {
        let files = &self.manifest.files;
        if index >= files.len() {
            return Err(invalid("entry index out of bounds"));
        }
        let offset = if let Some(bundle) = &self.bundle {
            bundle.files[index].offset
        } else {
            files[..index]
                .iter()
                .fold(HEADER.len() as u64, |offset, file| {
                    offset + file.compressed_size
                })
        };
        self.reader.seek(SeekFrom::Start(offset))?;
        Ok(())
    }

    fn decode_entry(&mut self, index: usize, mut output: impl Write) -> io::Result<()> {
        let codec = self.codec(index);
        let mut reader = EntryDecoder::new(&mut self.reader, &self.manifest.files[index], codec)?;
        let mut buffer = [0; 65536];
        loop {
            let count = reader.read(&mut buffer)?;
            if count == 0 {
                return output.flush();
            }
            output.write_all(&buffer[..count])?;
        }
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
        for index in 0..self.manifest.files.len() {
            self.decode_entry(index, output(&self.manifest.files[index])?)?;
        }
        Ok(())
    }
}

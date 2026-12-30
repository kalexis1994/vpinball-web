//! Stage reviewed VPW editions as portable VPBs. Never replace or move a source.
//! Usage: migrate_table_bundles INPUT_DIRECTORY STAGING_DIRECTORY
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
};
use vpw_package::{BundleEncoder, Manifest, Package};
use vpw_table::launcher::catalog;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Sources = BTreeMap<String, PathBuf>;
type Artwork = BTreeMap<String, Vec<u8>>;

fn open(path: &Path) -> io::Result<Package<File>> {
    Package::open(File::open(path)?)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or("Missing input directory")?);
    let output = PathBuf::from(args.next().ok_or("Missing staging directory")?);
    if args.next().is_some() {
        return Err("Expected exactly two directories".into());
    }
    let mut sources = Sources::new();
    let mut paths = Vec::new();
    let mut failed = 0;
    for entry in fs::read_dir(&input)? {
        let path = entry?.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vpw"))
        {
            continue;
        }
        match open(&path) {
            Ok(package) if package.bundle_index().is_none() => {
                let hash = package.manifest().files[0].sha256.clone();
                sources.entry(hash).or_insert_with(|| path.clone());
                paths.push(path);
            }
            _ => {
                eprintln!("Invalid VPW: {}", path.display());
                failed += 1;
            }
        }
    }
    if sources.is_empty() {
        return Err("No valid VPW sources".into());
    }
    fs::create_dir_all(&output)?;
    if input.canonicalize()? == output.canonicalize()? {
        return Err("Stage bundles outside the source directory".into());
    }
    paths.sort();
    for path in &paths {
        let destination = output.join(path.file_name().unwrap()).with_extension("vpb");
        match migrate(path, &destination, &sources) {
            Ok(status) => println!("{status} {}", destination.display()),
            Err(error) => {
                eprintln!("Failed {}: {error}", path.display());
                failed += 1;
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} migrations failed").into());
    }
    Ok(())
}

fn reviewed_artwork(package: &mut Package<File>, sources: &Sources) -> Result<Artwork> {
    let hash = package.manifest().files[0].sha256.clone();
    for index in 1..package.manifest().files.len() {
        let entry = &package.manifest().files[index];
        match entry.name.as_str() {
            "launcher.json" => {
                if entry.original_size > 1 << 20 {
                    return Err("Oversized legacy profile".into());
                }
                let profile: serde_json::Value =
                    serde_json::from_slice(&package.read_entry(index)?)?;
                if profile["schema"] != 1 || profile["tableSha256"] != hash {
                    return Err("Unexpected legacy profile".into());
                }
            }
            "launcher.jpg" => package.copy_entry(index, io::sink())?,
            _ => {}
        }
    }
    let donor = catalog::donor(&hash)
        .map(|key| -> Result<_> {
            Ok(open(sources.get(key).ok_or("Missing local artwork source")?)?.read_table()?)
        })
        .transpose()?;
    let files = catalog::export(&hash, donor.as_deref())?;
    let profile: serde_json::Value = serde_json::from_slice(&files["launcher.json"])?;
    if profile.get("fallback").is_some() {
        return Err("Incomplete artwork".into());
    }
    Ok(files)
}

fn retained(name: &str) -> bool {
    !matches!(name, "launcher.json" | "launcher.jpg")
}

fn encode(path: &Path, source: &Manifest, artwork: &Artwork, mut output: File) -> Result<()> {
    let mut files = Vec::new();
    for (index, entry) in source.files.iter().enumerate() {
        if retained(&entry.name) {
            let reader: Box<dyn Read> = Box::new(open(path)?.into_entry(index)?);
            files.push((entry.name.clone(), entry.original_size, reader));
        }
    }
    for (name, bytes) in artwork {
        files.push((
            name.clone(),
            bytes.len() as u64,
            Box::new(Cursor::new(bytes)),
        ));
    }
    let mut encoder = BundleEncoder::new(files, source.rom_set.clone())?;
    while let Some(bytes) = encoder.next_chunk()? {
        output.write_all(&bytes)?;
    }
    encoder.finish(&mut output)?;
    output.sync_all()?;
    Ok(())
}

fn verify(path: &Path, source: &Manifest, artwork: &Artwork) -> Result<()> {
    let mut restored = open(path)?;
    let expected = source
        .files
        .iter()
        .filter(|file| retained(&file.name))
        .map(|file| (file.name.clone(), file.original_size, file.sha256.clone()))
        .chain(artwork.iter().map(|(name, bytes)| {
            (
                name.clone(),
                bytes.len() as u64,
                vpw_package::table_digest(bytes),
            )
        }));
    let actual = restored
        .manifest()
        .files
        .iter()
        .map(|file| (file.name.clone(), file.original_size, file.sha256.clone()));
    if restored.bundle_index().is_none()
        || restored.manifest().rom_set != source.rom_set
        || !actual.eq(expected)
    {
        return Err("Restored payloads or firmware differ".into());
    }
    restored.verify()?;
    Ok(())
}

fn migrate(path: &Path, destination: &Path, sources: &Sources) -> Result<&'static str> {
    let mut source = open(path)?;
    let artwork = reviewed_artwork(&mut source, sources)?;
    stage(path, destination, &mut source, &artwork)
}

fn stage(
    path: &Path,
    destination: &Path,
    source: &mut Package<File>,
    artwork: &Artwork,
) -> Result<&'static str> {
    if destination.try_exists()? {
        source.verify()?;
        verify(destination, source.manifest(), artwork)?;
        return Ok("Reverified");
    }
    // Link only after validation. Unlike rename this cannot clobber an existing file.
    let temporary = destination.with_extension(format!("{}.partial", std::process::id()));
    let output = File::create_new(&temporary)?;
    let result = (|| -> Result<_> {
        encode(path, source.manifest(), artwork, output)?;
        verify(&temporary, source.manifest(), artwork)?;
        fs::hard_link(&temporary, destination)?;
        Ok("Migrated")
    })();
    fs::remove_file(temporary)?;
    result
}

#[cfg(test)]
#[path = "migration/tests.rs"]
mod tests;

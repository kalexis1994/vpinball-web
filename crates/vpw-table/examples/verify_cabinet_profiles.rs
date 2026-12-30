//! Check exported cabinet artwork against local VPX textures in a fresh bundle.
//! Usage: verify_cabinet_profiles SOURCE_PATHS.json NEW_OUTPUT_DIRECTORY
//! The input is a JSON array of loose VPX paths. Each output directory keeps
//! the profile, portable donor prints and the resolved panels for inspection.
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use vpw_table::{
    ParsedTable,
    launcher::{artwork::Surface, catalog},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let input = args.next().ok_or("Supply a JSON array of VPX paths")?;
    let output = PathBuf::from(args.next().ok_or("Supply a fresh output directory")?);
    let paths: Vec<PathBuf> = serde_json::from_slice(&fs::read(input)?)?;
    let mut sources = BTreeMap::new();
    for path in paths {
        let digest = catalog::reviewed_digest(&fs::read(&path)?)
            .ok_or_else(|| format!("Unknown edition {}", path.display()))?;
        if sources.insert(digest, path).is_some() {
            return Err("Duplicate input".into());
        }
    }
    fs::create_dir(&output)?;
    for (hash, path) in &sources {
        let donor = catalog::donor(hash)
            .map(|key| sources.get(key).ok_or("Missing local donor"))
            .transpose()?;
        verify(hash, path, donor, &output.join(hash))?;
    }
    Ok(())
}

fn verify(hash: &str, path: &Path, donor: Option<&PathBuf>, root: &Path) -> Result<()> {
    let bytes = donor.map(fs::read).transpose()?;
    let files = catalog::export(hash, bytes.as_deref())?;
    drop(bytes);
    let profile: Value = serde_json::from_slice(&files["launcher.json"])?;
    assert_eq!(profile["tableSha256"], hash);
    assert!(profile.get("fallback").is_none());
    assert_eq!(profile.get("attribution").is_some(), donor.is_some());
    fs::create_dir(root)?;
    let mut assets = Vec::new();
    for (name, bytes) in files {
        let file = root.join(name);
        fs::write(&file, bytes)?;
        assets.push(file);
    }
    let bundle = root.join("review.vpb");
    vpw_package::pack_bundle(path, &assets, None, &bundle)?;
    let (table, scene, _) = ParsedTable::from_path(&bundle)?.into_player_scene();
    drop(table);
    fs::remove_file(bundle)?;
    let mappings = profile["panels"].as_object().ok_or("Missing panels")?;
    for name in mappings.keys() {
        let surface: Surface = serde_json::from_value(Value::String(name.clone()))?;
        if surface == Surface::Backglass {
            continue;
        } // Covered by the live display test.
        let pixels = scene
            .cabinet_panels
            .get(&surface)
            .ok_or_else(|| format!("{} missing {name}", path.display()))?;
        assert_eq!(Some(pixels.dimensions()), surface.dimensions());
        pixels.save(root.join(format!("resolved-{name}.png")))?;
    }
    if let Some(donor) = donor {
        let (_, reference, _) = ParsedTable::from_path(donor)?.into_player_scene();
        for (surface, print) in &scene.cabinet_panels {
            assert!(
                reference.cabinet_panels.get(surface) == Some(print),
                "Source mismatch for {surface:?}"
            );
        }
    }
    println!("{}\t{}\t{}", hash, mappings.len(), path.display());
    Ok(())
}

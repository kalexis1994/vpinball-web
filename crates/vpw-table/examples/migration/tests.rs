use super::*;
use std::io::Seek;

#[test]
fn preserve_companions_and_reject_damaged_sources_or_conflicting_outputs() -> Result<()> {
    let root = std::env::temp_dir().join(format!("bundle-migration-{}", std::process::id()));
    fs::create_dir(&root)?;
    let table = root.join("table.vpx");
    fs::write(&table, b"table bytes")?;
    let mut assets = Vec::new();
    for (name, data) in [
        ("set.zip", "PK\x03\x04bytes"),
        ("instructions.pdf", "companion"),
        ("table.directb2s", "glass"),
        ("launcher.jpg", "obsolete preview"),
        ("launcher.json", r#"{"schema":1,"tableSha256":"unrelated"}"#),
    ] {
        let path = root.join(name);
        fs::write(&path, data)?;
        assets.push(path);
    }
    let original = root.join("table.vpw");
    let target = root.join("table.vpb");
    vpw_package::pack(&table, &assets, Some("set".into()), &original)?;
    let mut source = open(&original)?;
    assert!(reviewed_artwork(&mut source, &Sources::new()).is_err());
    let mut art = Artwork::new();
    art.insert("launcher.json".into(), br#"{"schema":2}"#.to_vec());
    assert_eq!(stage(&original, &target, &mut source, &art)?, "Migrated");
    assert_eq!(stage(&original, &target, &mut source, &art)?, "Reverified");
    {
        let mut bundle = open(&target)?;
        assert_eq!(bundle.manifest().rom_index(), Some(1));
        assert_eq!(bundle.manifest().files.len(), 5);
        assert_eq!(bundle.read_entry(1)?, b"PK\x03\x04bytes");
        assert_eq!(bundle.read_entry(2)?, b"companion");
        assert_eq!(bundle.read_entry(3)?, b"glass");
        assert_eq!(bundle.read_entry(4)?, art["launcher.json"]);
    }
    fs::write(&target, b"another file")?;
    assert!(stage(&original, &target, &mut source, &art).is_err());
    assert_eq!(fs::read(&target)?, b"another file");
    fs::remove_file(&target)?;
    let mut damaged = File::options().write(true).open(&original)?;
    damaged.seek(io::SeekFrom::Start(8))?;
    damaged.write_all(&[0; 4])?;
    drop(damaged);
    assert!(stage(&original, &target, &mut source, &art).is_err());
    assert!(!target.exists());
    assert_eq!(fs::read_dir(&root)?.count(), assets.len() + 2);
    drop(source);
    fs::remove_dir_all(root)?;
    Ok(())
}

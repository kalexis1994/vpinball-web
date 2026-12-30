//! Exercise the same in-memory and native entry points as the player and probe.
use std::fs;
use std::io::{Cursor, Read, Write};
use vpin::vpx::VPX;
use vpw_physics::PhysicsProfile;
use vpw_table::{
    ParsedTable, parse_for_play, physics_profile, read_for_play, read_path_with_profile,
    read_with_profile, summarize,
};

fn table_with_modern_physics() -> Vec<u8> {
    let mut table = VPX::default();
    table.info.table_name = Some("Test table".to_owned());
    table.gamedata.code.string = "Const cGameName = \"example_01\"\nController.Run".into();
    let bytes = vpin::vpx::to_bytes(&table).unwrap();
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
    let mut records = Vec::new();
    file.open_stream("GameStg/GameData")
        .unwrap()
        .read_to_end(&mut records)
        .unwrap();
    {
        let mut stream = file.create_stream("GameStg/GameData").unwrap();
        stream
            .write_all(&[8u32.to_le_bytes(), *b"PHPR", 1u32.to_le_bytes()].concat())
            .unwrap();
        stream.write_all(&records).unwrap();
    }
    file.into_inner().into_inner()
}

#[test]
fn portable_art_is_bound_to_the_vpx_even_when_the_bundle_and_table_are_renamed() {
    use vpw_table::launcher::artwork::Surface;
    let directory = std::env::temp_dir().join(format!("vpb-art-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("renamed.vpx");
    let metadata = directory.join("launcher.json");
    let print = directory.join("panel-cabinetLeft.png");
    let original = table_with_modern_physics();
    fs::write(&source, &original).unwrap();
    let ink = image::Rgba([22u8, 66, 99, 255]);
    image::RgbaImage::from_pixel(4, 1, ink)
        .save(&print)
        .unwrap();
    let render = |digest: String| {
        let profile = serde_json::json!({
            "schema": 2, "tableSha256": digest, "machine": {"name": "Original name"},
            "panels": {
                "cabinetLeft": {"source": {"kind": "asset", "id": "panel-cabinetLeft.png"}}
            }
        });
        fs::write(&metadata, profile.to_string()).unwrap();
        let mut bundle = Vec::new();
        vpw_package::write_bundle(
            &source,
            &[metadata.clone(), print.clone()],
            None,
            &mut bundle,
        )
        .unwrap();
        ParsedTable::from_bytes(&bundle)
            .unwrap()
            .into_player_scene()
            .1
            .cabinet_panels
    };
    let panels = render(vpw_package::table_digest(&original));
    assert_eq!(panels.len(), 1);
    assert_eq!(*panels[&Surface::CabinetLeft].get_pixel(0, 0), ink);
    let mut other = original;
    other[0] ^= 1;
    assert!(render(vpw_package::table_digest(&other)).is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn optional_card_is_bound_to_the_table_and_has_a_verified_photo() {
    let directory = std::env::temp_dir().join(format!("vpw-card-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("table.vpx");
    let archive = directory.join("source.vpw");
    let metadata = directory.join("launcher.json");
    let photo = directory.join("launcher.jpg");
    fs::write(&source, table_with_modern_physics()).unwrap();
    let manifest = vpw_package::pack(&source, &[], None, &archive).unwrap();
    assert!(vpw_table::launcher::read(&fs::read(&archive).unwrap()).is_none());
    image::RgbImage::new(960, 540).save(&photo).unwrap();
    let profile = |hash: &str, target: &str| {
        let json = serde_json::json!({
            "schema": 1, "tableSha256":hash,
            "machine":{"name":"Orbit","year":1985,"players":2,"manufacturer":"Studio","designers":[]}
        });
        fs::write(&metadata, json.to_string()).unwrap();
        let path = directory.join(target);
        vpw_package::append_assets(&archive, &[metadata.clone(), photo.clone()], &path).unwrap();
        vpw_table::launcher::read(&fs::read(path).unwrap())
    };
    let hash = &manifest.files[0].sha256;
    assert!(profile("wrong", "wrong.vpw").is_none());
    let card = profile(hash, "good.vpw").unwrap();
    assert_eq!(card.photo.unwrap(), fs::read(&photo).unwrap());
    fs::write(&photo, b"invalid").unwrap();
    assert!(profile(hash, "invalid.vpw").unwrap().photo.is_none());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn package_and_vpx_share_summary_script_profile_and_scene() {
    let directory = std::env::temp_dir().join(format!("vpw-table-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("game.vpx");
    let package = directory.join("game.vpw");
    let original = table_with_modern_physics();
    fs::write(&source, &original).unwrap();
    vpw_package::pack(&source, &[], Some("example_01".into()), &package).unwrap();
    fs::remove_file(&source).unwrap();
    let (_, scene, profile) = read_path_with_profile(&package, None).unwrap();
    let mut bytes = fs::read(&package).unwrap();
    fs::remove_file(&package).unwrap();
    fs::remove_dir(directory).unwrap();

    assert_eq!(profile, PhysicsProfile::V10_9);
    assert_eq!(scene.physics.profile, profile);
    assert_eq!(physics_profile(&bytes), profile);
    let summary = summarize(&bytes).unwrap();
    assert_eq!(summary.table_name.as_deref(), Some("Test table"));
    assert_eq!(summary.rom, summarize(&original).unwrap().rom);
    assert_eq!(
        summary.rom.zip_file_name().as_deref(),
        Some("example_01.zip")
    );
    let vpx = parse_for_play(&bytes).unwrap();
    assert_eq!(
        vpx.gamedata.code.string,
        parse_for_play(&original).unwrap().gamedata.code.string
    );
    let (_, scene, original_profile) = ParsedTable::from_bytes(&bytes).unwrap().into_scene(None);
    assert_eq!(original_profile, profile);
    assert_eq!(scene.physics.profile, profile);
    let (_, converted, file_profile) =
        read_with_profile(&bytes, Some(PhysicsProfile::V10_8)).unwrap();
    assert_eq!(converted.physics.profile, PhysicsProfile::V10_8);
    assert_eq!(file_profile, profile);
    assert_eq!(read_for_play(&bytes).unwrap().1.physics.profile, profile);

    bytes[8] ^= 1;
    assert!(read_for_play(&bytes).is_err());
    assert!(summarize(&bytes).is_err());
}

#[test]
fn bundle_loads_the_selected_firmware_backglass_and_original_physics() {
    let directory = std::env::temp_dir().join(format!("vpb-load-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("test.vpx");
    let glass = directory.join("test.directB2S");
    let archive = directory.join("example_01.zip");
    let bundle = directory.join("test.vpb");
    let firmware = b"PK\x03\x04opaque test firmware";
    let original = table_with_modern_physics();
    fs::write(&source, &original).unwrap();
    fs::write(&glass, b"backglass").unwrap();
    fs::write(&archive, firmware).unwrap();
    vpw_package::pack_bundle(
        &source,
        &[archive, glass],
        Some("example_01".into()),
        &bundle,
    )
    .unwrap();

    let bytes = fs::read(&bundle).unwrap();
    assert_eq!(
        vpw_table::embedded_backglass(&bytes).unwrap().unwrap(),
        b"backglass"
    );
    assert!(summarize(&bytes).unwrap().rom_embedded);
    assert_eq!(
        summarize(&bytes).unwrap().rom,
        summarize(&original).unwrap().rom
    );
    for parsed in [
        ParsedTable::from_path(&bundle),
        ParsedTable::from_bytes(&bytes),
    ] {
        let table = parsed.unwrap();
        let rom = table.embedded_rom.as_ref().unwrap();
        assert_eq!(rom.read("EXAMPLE_01").unwrap(), firmware);
        assert!(rom.read("unrelated").is_none());
        let (vpx, scene, profile) = table.into_scene(None);
        assert_eq!(profile, PhysicsProfile::V10_9);
        assert_eq!(scene.physics.profile, profile);
        assert_eq!(
            vpx.gamedata.code.string,
            parse_for_play(&original).unwrap().gamedata.code.string
        );
    }

    let other = directory.join("unrelated.zip");
    fs::write(&other, firmware).unwrap();
    let mut mismatch = Vec::new();
    vpw_package::write_bundle(&source, &[other], Some("unrelated".into()), &mut mismatch).unwrap();
    assert!(summarize(&mismatch).is_err());
    assert!(ParsedTable::from_bytes(&mismatch).is_err());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unsupported_package_is_not_retried_as_vpx() {
    let error = summarize(b"VPW\x1a\x02\0\0\0").unwrap_err();
    assert!(error.to_string().contains("package format or version"));
}

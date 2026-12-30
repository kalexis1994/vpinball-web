use super::{Fixture, rewrite};
use serde_json::json;
use std::fs;
use std::io::{self, Cursor};
use std::process::Command;
use vpw_package::{Codec, FileRole, Firmware, Package, is_package, pack_bundle, write_bundle};

fn sample(fixture: &Fixture) -> Vec<u8> {
    let rom = fixture.0.join("game_01.ZIP");
    fs::write(&rom, b"PK\x03\x04opaque test firmware").unwrap();
    let mut bytes = Vec::new();
    write_bundle(
        &fixture.table(),
        &[rom, fixture.asset()],
        Some("game_01".into()),
        &mut bytes,
    )
    .unwrap();
    bytes
}

#[test]
fn non_seekable_output_is_repeatable_and_supports_independent_reads() {
    let fixture = Fixture::new();
    let bytes = sample(&fixture);
    assert_eq!(bytes, sample(&fixture));
    assert_eq!(&bytes[..8], b"VPB\x1a\x01\0\0\0");
    assert!(is_package(&bytes[..4]));
    let mut package = Package::open(Cursor::new(&bytes)).unwrap();
    let index = package.bundle_index().unwrap();
    assert_eq!(index.files[0].role, FileRole::Table);
    assert_eq!(index.files[0].codec, Codec::Zstd);
    assert_eq!(index.files[1].codec, Codec::Stored);
    assert_eq!(index.files[2].role, FileRole::Backglass);
    assert_eq!(package.manifest().rom_index(), Some(1));
    assert_eq!(package.read_entry(2).unwrap(), b"backglass");
    let mut archive = Vec::new();
    package.copy_entry(1, &mut archive).unwrap();
    assert_eq!(archive, fs::read(fixture.0.join("game_01.ZIP")).unwrap());
    assert_eq!(
        package.read_table().unwrap(),
        fs::read(fixture.table()).unwrap()
    );
    assert!(package.copy_entry(3, io::sink()).is_err());
    package.verify().unwrap();
}

#[test]
fn cli_restores_all_assets_in_a_new_process_without_sources() {
    let fixture = Fixture::new();
    let names = [
        "Café [v1].VPX",
        "Café [v1].directb2s",
        "game_01.ZIP",
        "launcher.json",
        "launcher.jpg",
        "extra.bin",
    ];
    let payloads = [
        b"table".as_slice(),
        b"glass",
        b"PK\x03\x04rom",
        b"{}",
        b"photo",
        b"",
    ];
    for (name, payload) in names.iter().zip(payloads) {
        fs::write(fixture.0.join(name), payload).unwrap();
    }
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_vpw-package"))
            .current_dir(&fixture.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    run(&[
        "pack",
        names[0],
        "test.VPB",
        "--asset",
        names[1],
        "--rom-zip",
        names[2],
        "--asset",
        names[3],
        "--asset",
        names[4],
        "--asset",
        names[5],
    ]);
    for name in names {
        fs::remove_file(fixture.0.join(name)).unwrap();
    }
    let index: serde_json::Value = serde_json::from_slice(&run(&["list", "test.VPB"])).unwrap();
    assert_eq!(
        index["firmware"],
        json!({"status":"embedded","set":"game_01"})
    );
    assert_eq!(index["files"][3]["role"], "profile");
    assert_eq!(index["files"][4]["role"], "preview");
    run(&["verify", "test.VPB"]);
    run(&["unpack", "test.VPB", "out"]);
    for (name, payload) in names.iter().zip(payloads) {
        assert_eq!(fs::read(fixture.0.join("out").join(name)).unwrap(), payload);
    }
}

#[test]
fn distinguishes_missing_and_undeclared_firmware() {
    let fixture = Fixture::new();
    for (set, expected) in [
        (None, Firmware::Undeclared {}),
        (
            Some("game".into()),
            Firmware::Missing { set: "game".into() },
        ),
    ] {
        let mut bytes = Vec::new();
        write_bundle(&fixture.table(), &[], set, &mut bytes).unwrap();
        let package = Package::open(Cursor::new(bytes)).unwrap();
        assert_eq!(package.bundle_index().unwrap().firmware, expected);
        assert!(package.manifest().rom_index().is_none());
    }
}

#[test]
fn rejects_inconsistent_index_even_with_valid_public_checksum() {
    let bytes = sample(&Fixture::new());
    let collision = rewrite(&bytes, |index, _| {
        index["files"][2]["path"] = json!("GAME_01.zip");
        index["files"][2]["role"] = json!("firmware");
    });
    assert!(Package::open(Cursor::new(collision)).is_err());
    for (field, value) in [
        ("offset", json!(8)),
        ("offset", json!(u64::MAX)),
        ("stored_size", json!(0)),
        ("original_size", json!(1u64 << 32)),
        ("role", json!("asset")),
        ("codec", json!("unknown")),
        ("path", json!("other.zip")),
        ("sha256", json!("short")),
    ] {
        let bad = rewrite(&bytes, |index, _| index["files"][1][field] = value);
        assert!(Package::open(Cursor::new(bad)).is_err(), "{field}");
    }
    for path in [
        "../file",
        "C:drive",
        "NUL",
        "dir\\file",
        "CAFÉ [v1].vpx",
        "extra.vpb",
        "extra.vpx",
        "extra.vpw",
    ] {
        let bad = rewrite(&bytes, |index, _| {
            index["files"][2]["path"] = json!(path);
            index["files"][2]["role"] = json!("asset");
        });
        assert!(Package::open(Cursor::new(bad)).is_err(), "{path}");
    }
    for status in ["missing", "unknown", "undeclared"] {
        let bad = rewrite(&bytes, |index, _| {
            index["firmware"]["status"] = json!(status)
        });
        assert!(Package::open(Cursor::new(bad)).is_err());
    }
}

#[test]
fn rejects_truncation_version_changes_and_oversized_indexes() {
    let bytes = sample(&Fixture::new());
    for end in 0..bytes.len() {
        assert!(Package::open(Cursor::new(&bytes[..end])).is_err());
    }
    for index in [4, bytes.len() - 1, bytes.len() - 33] {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        assert!(Package::open(Cursor::new(bad)).is_err());
    }
}

#[test]
fn damaged_entries_fail_verification_and_roll_back_extraction() {
    let fixture = Fixture::new();
    let bytes = sample(&fixture);
    let package = Package::open(Cursor::new(&bytes)).unwrap();
    let out = fixture.0.join("out");
    for (index, file) in package.bundle_index().unwrap().files.iter().enumerate() {
        let mut bad = bytes.clone();
        bad[file.offset as usize] ^= 1;
        let mut damaged = Package::open(Cursor::new(bad)).unwrap();
        assert!(damaged.read_entry(index).is_err());
        assert!(damaged.read_entry((index + 1) % 3).is_ok());
        assert!(damaged.verify().is_err());
        assert!(damaged.unpack(&out).is_err());
        assert!(!out.exists());
    }
}

#[test]
fn preserves_existing_files_and_reports_failed_streams() {
    let fixture = Fixture::new();
    let path = fixture.0.join("bundle.vpb");
    let other = fixture.0.join("another.directb2s");
    fs::write(&other, b"second").unwrap();
    assert!(pack_bundle(&fixture.table(), &[fixture.asset(), other], None, &path).is_err());
    assert!(!path.exists());
    let original = sample(&fixture);
    fs::write(&path, &original).unwrap();
    assert!(pack_bundle(&fixture.table(), &[], None, &path).is_err());
    assert!(
        vpw_package::append_assets(&path, &[fixture.asset()], &fixture.0.join("out.vpw")).is_err()
    );
    assert_eq!(fs::read(path).unwrap(), original);
    let mut short = [0; 12];
    assert_eq!(
        write_bundle(&fixture.table(), &[], None, short.as_mut_slice())
            .unwrap_err()
            .kind(),
        io::ErrorKind::WriteZero
    );
}

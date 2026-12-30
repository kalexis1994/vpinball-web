#[path = "round_trip/bundle.rs"]
mod bundle;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use vpw_package::{Package, pack};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("vpw-package-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let fixture = Self(path);
        fs::write(fixture.table(), [0, 255, 1, 2].repeat(50000)).unwrap();
        fs::write(fixture.asset(), b"backglass").unwrap();
        fixture
    }

    fn table(&self) -> PathBuf {
        self.0.join("Café [v1].VPX")
    }

    fn asset(&self) -> PathBuf {
        self.0.join("Café [v1].directb2s")
    }

    fn bytes(&self) -> Vec<u8> {
        let path = self.0.join("table.vpw");
        pack(&self.table(), &[self.asset()], None, &path).unwrap();
        fs::read(path).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

// Recompute the public checksum so invalid metadata reaches structural checks.
fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Value, &mut Vec<u8>)) -> Vec<u8> {
    let footer = bytes.len() - 36;
    let length = u32::from_le_bytes(bytes[footer..footer + 4].try_into().unwrap()) as usize;
    let mut manifest = serde_json::from_slice(&bytes[footer - length..footer]).unwrap();
    let mut output = bytes[..footer - length].to_vec();
    edit(&mut manifest, &mut output);
    let metadata = serde_json::to_vec(&manifest).unwrap();
    output.extend(&metadata);
    output.extend((metadata.len() as u32).to_le_bytes());
    output.extend(Sha256::digest(metadata));
    output
}

#[test]
fn appending_artwork_preserves_existing_frames_and_rejects_duplicates() {
    let fixture = Fixture::new();
    let original = fixture.bytes();
    let source = fixture.0.join("table.vpw");
    let output = fixture.0.join("extended.vpw");
    let asset = fixture.0.join("launcher.json");
    fs::write(&asset, b"{}").unwrap();
    let files = std::slice::from_ref(&asset);
    let manifest = vpw_package::append_assets(&source, files, &output).unwrap();
    let prefix = 8 + manifest.files[..2]
        .iter()
        .map(|f| f.compressed_size as usize)
        .sum::<usize>();
    let extended = fs::read(&output).unwrap();
    assert_eq!(original[..prefix], extended[..prefix]);
    let mut package = Package::open(Cursor::new(extended)).unwrap();
    package.verify().unwrap();
    assert_eq!(package.read_entry(2).unwrap(), b"{}");
    assert!(vpw_package::append_assets(&output, files, &fixture.0.join("duplicate.vpw")).is_err());
    assert!(vpw_package::append_assets(&source, files, &source).is_err());
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
fn cli_preserves_binary_table_asset_and_external_rom_reference() {
    let fixture = Fixture::new();
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vpw-package"));
        command.current_dir(&fixture.0);
        command
    };
    let status = command()
        .arg("pack")
        .arg(fixture.table())
        .args(["game.vpw", "--rom", "TAF_L7", "--asset"])
        .arg(fixture.asset())
        .status()
        .unwrap();
    assert!(status.success());
    let list = command().args(["list", "game.vpw"]).output().unwrap();
    assert!(list.status.success());
    let metadata: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(metadata["rom_set"], "TAF_L7");
    assert_eq!(metadata["files"].as_array().unwrap().len(), 2);
    assert!(
        command()
            .args(["verify", "game.vpw"])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        command()
            .args(["unpack", "game.vpw", "out"])
            .status()
            .unwrap()
            .success()
    );
    for file in [fixture.table(), fixture.asset()] {
        let restored = fixture.0.join("out").join(file.file_name().unwrap());
        assert_eq!(fs::read(restored).unwrap(), fs::read(file).unwrap());
    }
}

#[test]
fn repeatable_packages_and_multiple_reads_support_empty_assets() {
    let fixture = Fixture::new();
    fs::write(fixture.asset(), []).unwrap();
    let bytes = fixture.bytes();
    let second = fixture.0.join("second.vpw");
    pack(&fixture.table(), &[fixture.asset()], None, &second).unwrap();
    assert_eq!(bytes, fs::read(second).unwrap());
    let mut package = Package::open(Cursor::new(bytes)).unwrap();
    assert!(package.manifest().rom_set.is_none());
    package.verify().unwrap();
    package.unpack(&fixture.0.join("restored")).unwrap();
    package.verify().unwrap();
}

#[test]
fn never_overwrites_existing_files_or_directories() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let destination = fixture.0.join("table.vpw");
    assert!(pack(&fixture.table(), &[], None, &destination).is_err());
    assert_eq!(bytes, fs::read(destination).unwrap());
    let mut package = Package::open(Cursor::new(bytes)).unwrap();
    assert!(package.unpack(&fixture.0).is_err());
    assert_eq!(fs::read(fixture.asset()).unwrap(), b"backglass");
}

#[test]
fn rejects_invalid_inputs_before_creating_package() {
    let fixture = Fixture::new();
    let destination = fixture.0.join("table.vpw");
    let rom = fixture.0.join("example.zip");
    fs::write(&rom, b"example").unwrap();
    assert!(pack(&fixture.table(), &[rom], None, &destination).is_err());
    assert!(
        pack(
            &fixture.table(),
            &[fixture.asset(), fixture.asset()],
            None,
            &destination
        )
        .is_err()
    );
    assert!(pack(&fixture.asset(), &[], None, &destination).is_err());
    assert!(pack(&fixture.table(), &[], Some("../bad".into()), &destination).is_err());
    assert!(!destination.exists());
}

#[test]
fn rejects_truncation_unknown_versions_and_broken_manifest_checksum() {
    let bytes = Fixture::new().bytes();
    for end in 0..bytes.len() {
        assert!(Package::open(Cursor::new(&bytes[..end])).is_err());
    }
    for index in [0, 4, bytes.len() - 37, bytes.len() - 1] {
        let mut modified = bytes.clone();
        modified[index] ^= 1;
        assert!(Package::open(Cursor::new(modified)).is_err());
    }
}

#[test]
fn rejects_traversal_devices_and_case_collisions_even_with_valid_checksum() {
    let bytes = Fixture::new().bytes();
    for name in [
        "../bad",
        r"..\bad",
        "/absolute",
        "C:bad",
        "x:stream",
        "NUL.txt",
        "Com1.bin",
        "file.",
        ".",
        "..",
        "café [v1].vpx",
        "other.vpx",
        "bad.zip",
    ] {
        let modified = rewrite(&bytes, |m, _| m["files"][1]["name"] = json!(name));
        assert!(Package::open(Cursor::new(modified)).is_err(), "{name}");
    }
    let modified = rewrite(&bytes, |m, payload| {
        let mut duplicate = m["files"][1].clone();
        duplicate["name"] = json!("CAFÉ [V1].DIRECTB2S");
        let length = duplicate["compressed_size"].as_u64().unwrap() as usize;
        payload.extend_from_within(payload.len() - length..);
        m["files"].as_array_mut().unwrap().push(duplicate);
    });
    assert!(Package::open(Cursor::new(modified)).is_err());
}

#[test]
fn rejects_impossible_sizes_and_unaccounted_payloads() {
    let bytes = Fixture::new().bytes();
    for field in ["original_size", "compressed_size"] {
        let modified = rewrite(&bytes, |m, _| m["files"][0][field] = json!(u64::MAX));
        assert!(Package::open(Cursor::new(modified)).is_err());
    }
    let modified = rewrite(&bytes, |_, payload| payload.push(0));
    assert!(Package::open(Cursor::new(modified)).is_err());
}

#[test]
fn rejects_surplus_frame_bytes_and_false_decompressed_lengths() {
    let bytes = Fixture::new().bytes();
    let modified = rewrite(&bytes, |m, payload| {
        payload.push(0);
        let size = &mut m["files"][1]["compressed_size"];
        *size = json!(size.as_u64().unwrap() + 1);
    });
    assert!(
        Package::open(Cursor::new(modified))
            .unwrap()
            .verify()
            .is_err()
    );
    for length in [0, 8, 10] {
        let modified = rewrite(&bytes, |m, _| {
            m["files"][1]["original_size"] = json!(length)
        });
        assert!(
            Package::open(Cursor::new(modified))
                .unwrap()
                .verify()
                .is_err()
        );
    }
}

#[test]
fn cli_embeds_the_selected_zip_and_restores_its_original_bytes() {
    let fixture = Fixture::new();
    // The packer stores opaque bytes. Board-specific content is checked at boot.
    let payload = b"PK\x03\x04opaque test payload";
    let firmware = fixture.0.join("example_01.ZIP");
    fs::write(&firmware, payload).unwrap();
    let output = fixture.0.join("standalone.vpw");
    assert!(
        Command::new(env!("CARGO_BIN_EXE_vpw-package"))
            .arg("pack")
            .arg(fixture.table())
            .arg(&output)
            .arg("--rom-zip")
            .arg(&firmware)
            .arg("--asset")
            .arg(fixture.asset())
            .status()
            .unwrap()
            .success()
    );
    let mut package = Package::open(fs::File::open(output).unwrap()).unwrap();
    assert_eq!(package.manifest().rom_set.as_deref(), Some("example_01"));
    let index = package.manifest().rom_index().unwrap();
    assert_eq!(package.read_entry(index).unwrap(), payload);
    let restored = fixture.0.join("restored");
    package.unpack(&restored).unwrap();
    assert_eq!(fs::read(restored.join("example_01.ZIP")).unwrap(), payload);
    let other = fixture.0.join("wrong.vpw");
    assert!(
        pack(
            &fixture.table(),
            &[firmware],
            Some("other_set".into()),
            &other
        )
        .is_err()
    );
    assert!(!other.exists());
}

#[test]
fn direct_reads_seek_to_one_frame_and_validate_only_the_requested_data() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let mut package = Package::open(Cursor::new(&bytes)).unwrap();
    assert_eq!(package.read_entry(1).unwrap(), b"backglass");
    assert!(package.read_entry(2).is_err());
    assert_eq!(
        package.read_table().unwrap(),
        fs::read(fixture.table()).unwrap()
    );
    package.verify().unwrap();

    let damaged = rewrite(&bytes, |_, frames| *frames.last_mut().unwrap() ^= 1);
    let mut package = Package::open(Cursor::new(damaged)).unwrap();
    assert!(package.read_table().is_ok());
    assert!(package.read_entry(1).is_err());
    assert!(package.verify().is_err());
    let bad_hash = rewrite(&bytes, |m, _| {
        m["files"][0]["sha256"] = json!("0".repeat(64))
    });
    let mut package = Package::open(Cursor::new(bad_hash)).unwrap();
    assert!(package.read_table().is_err());
    assert_eq!(package.read_entry(1).unwrap(), b"backglass");
}

#[test]
fn corrupt_second_file_rolls_back_the_entire_extraction() {
    let fixture = Fixture::new();
    let bytes = fixture.bytes();
    let destination = fixture.0.join("restored");
    let bad_hash = rewrite(&bytes, |m, _| {
        m["files"][1]["sha256"] = json!("0".repeat(64))
    });
    let bad_frame = rewrite(&bytes, |_, payload| *payload.last_mut().unwrap() ^= 1);
    for damaged in [bad_hash, bad_frame] {
        let mut package = Package::open(Cursor::new(damaged)).unwrap();
        assert!(package.verify().is_err());
        assert!(package.unpack(&destination).is_err());
        assert!(!destination.exists());
    }
}

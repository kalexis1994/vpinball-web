#![cfg(feature = "encode")]

use std::io::{self, Cursor, Read};
use vpw_package::{BundleEncoder, CHUNK_BYTES, Package};

#[test]
fn player_projection_skips_firmware_and_keeps_subsequent_assets_readable() {
    let mut encoder = BundleEncoder::new(
        vec![
            ("game.vpx".into(), 5, &b"table"[..]),
            ("game.zip".into(), 4, b"PK\x03\x04"),
            ("game.directb2s".into(), 5, b"glass"),
            ("media.json".into(), 2, b"{}"),
            ("pinup.pupzip".into(), 4, b"pack"),
        ],
        Some("game".into()),
    )
    .unwrap();
    let mut bytes = Vec::new();
    while let Some(block) = encoder.next_chunk().unwrap() {
        bytes.extend(block);
    }
    let index = encoder.finish(&mut bytes).unwrap();
    let mut view = bytes[..8].to_vec();
    for file in [&index.files[0], &index.files[2]] {
        view.extend_from_slice(
            &bytes[file.offset as usize..(file.offset + file.stored_size) as usize],
        );
    }
    view.extend(index.player_footer().unwrap());
    let mut package = Package::open(Cursor::new(view)).unwrap();
    assert!(package.manifest().rom_index().is_none());
    assert_eq!(package.read_entry(0).unwrap(), b"table");
    assert_eq!(package.read_entry(1).unwrap(), b"glass");
    assert_eq!(index.files.len(), 5);
    assert_eq!(index.files[4].codec, vpw_package::Codec::Stored);
    assert_eq!(package.manifest().files.len(), 2);
}

#[test]
fn variable_reads_match_native_extraction_across_chunk_boundaries() {
    let source: Vec<_> = (0..2 * CHUNK_BYTES + 1).map(|n| (n % 251) as u8).collect();
    let mut encoder = BundleEncoder::new(
        vec![
            ("data.vpx".into(), source.len() as u64, source.as_slice()),
            ("empty.bin".into(), 0, &[]),
            ("launcher.jpg".into(), 4, b"test"),
        ],
        None,
    )
    .unwrap();
    let mut bytes = Vec::new();
    while let Some(block) = encoder.next_chunk().unwrap() {
        assert!(block.len() < 2 * CHUNK_BYTES);
        bytes.extend(block);
    }
    encoder.finish(&mut bytes).unwrap();
    let package = Package::open(Cursor::new(&bytes)).unwrap();
    let mut reader = package.into_entry(0).unwrap();
    let mut recovered = Vec::new();
    let mut buffer = [0; 3197];
    loop {
        let n = reader.read(&mut buffer).unwrap();
        if n == 0 {
            break;
        }
        recovered.extend_from_slice(&buffer[..n]);
    }
    assert_eq!(recovered, source);
    let mut package = Package::open(Cursor::new(&bytes)).unwrap();
    assert_eq!(package.read_entry(1).unwrap(), Vec::<u8>::new());
    assert_eq!(package.read_entry(2).unwrap(), b"test");
}

#[test]
fn partial_or_resized_sources_cannot_commit_an_index() {
    let encoder = || BundleEncoder::new(vec![("table.vpx".into(), 3, &b"abc"[..])], None).unwrap();
    let mut partial = encoder();
    partial.next_chunk().unwrap();
    assert!(partial.finish(io::sink()).is_err());
    for size in [2, 4] {
        let mut invalid =
            BundleEncoder::new(vec![("table.vpx".into(), size, &b"abc"[..])], None).unwrap();
        invalid.next_chunk().unwrap();
        assert!(invalid.next_chunk().is_err());
        assert!(invalid.finish(io::sink()).is_err());
    }
}

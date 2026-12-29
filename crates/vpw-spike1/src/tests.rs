use super::{Firmware, Game, find, is_spike_set, memory::AddressSpace, update};
use arm32_cpu::Memory;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[test]
fn only_equivalent_revisions_can_supply_a_missing_reel_game() {
    for (requested, parent) in [("PABST_101", "pabst_102"), ("primus_103", "primus_104")] {
        let game = find(requested).unwrap();
        assert_eq!(game.compatible_parent(), Some(parent));
        let replacement = find(parent).unwrap();
        assert_eq!(replacement.folder, game.folder);
        assert_eq!(replacement.lamps, game.lamps);
        assert_eq!(replacement.compatible_parent(), None);
    }
    assert_eq!(find("gbust_117h").unwrap().compatible_parent(), None);
}

const SAMPLE: Game = Game {
    set: "test_100",
    folder: "test",
    lamps: 1,
    files: &[("game", 9, 0xcbf4_3926), ("image.bin", 3, 0x3524_41c2)],
};

fn archive(method: CompressionMethod, names: &[&str]) -> Vec<u8> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for &name in names {
        out.start_file(
            name,
            SimpleFileOptions::default().compression_method(method),
        )
        .unwrap();
        out.write_all(if name.ends_with("game") {
            b"123456789"
        } else {
            b"abc"
        })
        .unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn checks_deflated_and_stored_sets_and_rejects_ambiguous_members() {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let data = archive(method, &["test/game", "test/image.bin"]);
        let mut rom = Firmware::open(SAMPLE, Cursor::new(data)).unwrap();
        rom.verify_all().unwrap();
        let mut buffer = [0; 2];
        super::memory::files::Source::read_at(&mut rom, 1, 1, &mut buffer).unwrap();
        assert_eq!(buffer, *b"bc");
        assert!(super::memory::files::Source::read_at(&mut rom, 1, 2, &mut buffer).is_err());
        assert!(rom.start().is_err()); // valid CRC but not executable
        for names in [
            &["game"][..],
            &["game", "test/game", "image.bin"],
            &["game", "image.bin", "Image.bin"],
        ] {
            assert!(Firmware::open(SAMPLE, Cursor::new(archive(method, names))).is_err());
        }
    }
}

#[test]
fn inspection_skips_asset_data_but_full_audit_detects_corruption() {
    let mut data = archive(CompressionMethod::Stored, &["game", "image.bin"]);
    let offset = data.windows(3).position(|w| w == b"abc").unwrap();
    data[offset] ^= 1;
    let mut rom = Firmware::open(SAMPLE, Cursor::new(data)).unwrap();
    assert!(rom.verify_all().unwrap_err().contains("image.bin"));
}

#[test]
fn unmap_splits_and_merges_ranges_and_file_pages_remain_read_only() {
    let bytes = archive(CompressionMethod::Stored, &["game", "image.bin"]);
    let mut rom = Firmware::open(SAMPLE, Cursor::new(bytes)).unwrap();
    let mut mem = AddressSpace::new(0x8100);
    let addr = mem.map_anonymous(12288).unwrap();
    mem.w32(addr + 4096, 123);
    mem.unmap(addr + 4096, 1).unwrap();
    assert!(!mem.accessible(addr, 12288));
    assert!(mem.accessible(addr + 8192, 4096));
    assert_eq!(mem.map_anonymous(4096), Some(addr + 4096));
    assert_eq!(mem.r32(addr + 4096), 0);
    mem.unmap(addr, 12288).unwrap();
    assert_eq!(mem.map_anonymous(12288), Some(addr));
    mem.files.source = Some(Box::new(&mut rom));
    let base = mem.files.map(1, 3, 0, 3).unwrap();
    assert_eq!(mem.r32(base), u32::from_le_bytes(*b"abc\0"));
    assert_eq!(mem.r8(base + 1), b'b');
    assert_eq!(mem.files.reads, 1);
    mem.w8(base, 0);
    assert_eq!(mem.fault.take(), Some(base));
    mem.unmap(base, 3).unwrap();
    let next = mem.files.map(0, 9, 0, 9).unwrap();
    assert_eq!(next, base);
    assert_eq!(mem.r8(next), b'1');
    assert_eq!(mem.files.reads, 2);
}

#[test]
fn sparse_guest_memory_bounds_and_heap_reuse() {
    let mut memory = AddressSpace::new(0x8100);
    assert_eq!(memory.brk(0), 0x9000);
    memory.brk(0xb000);
    memory.w32(0x9fff, 0x0abc_def1);
    assert_eq!(memory.r32(0x9fff), 0x0abc_def1);
    memory.brk(0x9000);
    memory.brk(0xb000);
    assert_eq!(memory.r32(0x9fff), 0);
    assert_eq!(memory.map_anonymous(u32::MAX), None);
    assert_eq!(memory.map_anonymous(1), Some(0x0800_0000));
    assert_eq!(memory.map_anonymous(1), Some(0x0800_1000));
    memory.w32(0xffff_0ffc, 0);
    assert_eq!(memory.fault, Some(0xffff_0ffc));
    assert_eq!(memory.r32(0xffff_0ffc), 2);
}

fn record(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = tag.to_vec();
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(payload);
    bytes
}

fn update_file() -> Vec<u8> {
    let mut index = vec![0; 48];
    index[..4].copy_from_slice(b"test");
    index[40] = 2;
    index[44] = 12;
    index.extend(record(b"STRS", b"test/game\0test/image.bin\0"));
    for (name, size, offset) in [(0, 9, 0), (10, 3, 9)] {
        let mut info = [0; 60];
        info[0] = name;
        info[4] = size;
        info[8] = offset;
        info[12] = size;
        index.extend(record(b"FINF", &info));
    }
    index.extend(record(b"FEND", &[]));
    let mut body = record(b"SIDX", &index);
    body.extend(record(b"SDAT", &[]));
    body.extend(b"123456789abc");
    let block = record(b"SPK0", &body);
    let mut file = b"SPKS".to_vec();
    file.extend((block.len() as u32).to_le_bytes());
    file.extend(1u32.to_le_bytes());
    file.extend(block);
    file.extend(record(b"SEND", &[0; 4]));
    file
}

#[test]
fn update_roundtrip_checks_boundaries_and_payload() {
    let mut data = update_file();
    let mut dest = Cursor::new(Vec::new());
    update::write_rom(SAMPLE, Cursor::new(&data), &mut dest).unwrap();
    Firmware::open(SAMPLE, dest).unwrap().verify_all().unwrap();
    for len in 0..data.len() {
        assert!(
            update::write_rom(SAMPLE, Cursor::new(&data[..len]), Cursor::new(Vec::new())).is_err()
        );
    }
    let last = data.len() - 13;
    data[last] ^= 1;
    assert!(update::write_rom(SAMPLE, Cursor::new(data), Cursor::new(Vec::new())).is_err());
}

#[test]
fn update_uses_the_trailer_offset_to_skip_the_installer() {
    let mut data = b"SPKS not a game".to_vec();
    let offset = data.len() as u32;
    data.extend(update_file());
    let trailer = data.len() - 4;
    data[trailer..].copy_from_slice(&offset.to_le_bytes());
    let mut dest = Cursor::new(Vec::new());
    update::write_rom(SAMPLE, Cursor::new(&data), &mut dest).unwrap();
    Firmware::open(SAMPLE, dest).unwrap().verify_all().unwrap();
    for invalid in [0, offset + 1, u32::MAX] {
        data[trailer..].copy_from_slice(&invalid.to_le_bytes());
        assert!(update::write_rom(SAMPLE, Cursor::new(&data), Cursor::new(Vec::new())).is_err());
    }
}

#[test]
fn registry_distinguishes_different_revisions_and_board_families() {
    assert_eq!(find("GbUsT_117H").unwrap().folder, "ghostbusters_le");
    assert!(find("gbust_117").is_none());
    assert!(is_spike_set("gbust_117"));
    assert!(!is_spike_set("godzilla"));
    assert!(!is_spike_set("sopranos"));
}

mod cold_boot;
use super::*;
use std::io::Read;
fn local_images(set: &str) -> Option<Vec<(String, Vec<u8>)>> {
    let path = std::path::PathBuf::from(std::env::var_os("VPW_ROMS")?).join(format!("{set}.zip"));
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).unwrap();
    let mut images = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        images.push((file.name().to_ascii_lowercase(), bytes));
    }
    Some(images)
}

#[test]
fn local_firmware_starts_sport_and_answers_the_host() {
    for set in ["afm_113b", "mm_109b", "tom_13", "tom_14hb"] {
        let Some(images) = local_images(set) else {
            continue;
        };
        let mut board = Dcs::from_images(set, images).unwrap().unwrap();
        let mut replies = Vec::new();
        let mut peak = 0f32;
        for _ in 0..3500 {
            board.advance(2000);
            if board.status() != 0 {
                replies.push(board.read_reply());
                assert_eq!(board.status(), 0);
            }
            for sample in board.take_audio_at(48000) {
                assert!(sample.is_finite() && sample.abs() <= 1.);
                peak = peak.max(sample.abs());
            }
        }
        assert_eq!(replies, [0x79, 1], "{set}");
        assert!(peak > 0.001, "{set} silent startup");
        let initial = board.audio_stats();
        board.advance(2_000_000);
        assert_eq!(
            board.audio_stats().samples - initial.samples,
            31250,
            "{set}"
        );
        println!("{set} boot replies {replies:?}, {initial:?}, peak {peak}");
    }
}

fn synthetic_board() -> Box<Dcs> {
    let images =
        ["afm_s2.l1", "afm_s3.l1", "afm_s4.l1"].map(|name| (name.to_owned(), vec![0; 0x100000]));
    Dcs::from_images("afm_113b", images.into())
        .unwrap()
        .unwrap()
}

#[test]
fn program_boot_uses_padded_24_bit_words_and_the_selected_page() {
    let mut board = synthetic_board();
    board.sockets[0][4096..4104].copy_from_slice(&[0x40, 0x12, 0x30, 0, 0x02, 0x80, 0x00, 0]);
    board.store_data(0x3000, 1);
    board.store_data(0x3fff, 0x200);
    board.advance(2);
    assert_eq!(board.cpu.core.data[0], 0x123);
    assert!(board.cpu.idle);
    assert_eq!(board.control[31] & 0x200, 0);
}

#[test]
fn dcs95_selects_socket_half_page_and_independent_ram_banks() {
    let mut board = synthetic_board();
    board.sockets[1][0x81001] = 0x56;
    board.store_data(0x3000, 2);
    board.store_data(0x3100, 5);
    assert_eq!(board.read_data(1), 0x56);
    board.store_data(0x2003, 42);
    board.store_data(0x3200, 8);
    assert_eq!(board.read_data(0x2003), 0);
    board.store_data(0x2003, 77);
    board.store_data(0x3200, 0);
    assert_eq!(board.read_data(0x2003), 42);
}

#[test]
fn command_interrupt_is_acknowledged_by_the_board_specific_latch() {
    for layout in [Layout::Original, Layout::Wpc95] {
        let mut board = synthetic_board();
        board.layout = layout;
        board.cpu.idle = true;
        board.cpu.mask = 32;
        board.command(0x45);
        board.cpu.interrupt(board.command_ready);
        assert_eq!(board.cpu.pc, 4);
        assert!(!board.cpu.idle);
        if layout == Layout::Original {
            assert_eq!(board.read_program(0x3000), 0x45);
            board.store_program(0x3000, 0xa9);
        } else {
            assert_eq!(board.read_data(0x3300), 0x45);
            board.store_data(0x3300, 0xa9);
        }
        assert!(!board.command_ready);
        assert_eq!(board.status(), 128);
        assert_eq!(board.read_reply(), 0xa9);
        assert_eq!(board.status(), 0);
    }
}

#[test]
fn circular_serial_dma_is_invariant_to_mixer_chunk_size() {
    let render = |chunks: u32| {
        let mut board = synthetic_board();
        board.cpu.idle = true;
        board.control[31] = 0x800;
        board.control[15] = 2;
        board.control[17] = 9;
        board.cpu.index[0] = 0x1002;
        board.cpu.modify[0] = 2;
        // Use an in-band waveform. A sign change every single sample
        // would exercise only the resampler's Nyquist stop band.
        board.cpu.length[0] = 16;
        for i in 0..8 {
            board.data[0x1000 + 2 * i] = if i < 4 { 0x4000 } else { 0xc000 };
        }
        board.start_transmit();
        let mut out = Vec::new();
        for _ in 0..chunks {
            board.advance(12800 / chunks);
            out.extend(board.take_audio_at(48000));
        }
        assert_eq!(board.audio_stats().samples, 200);
        assert_eq!(board.cpu.pending & 4, 4);
        assert!(out.iter().any(|&v| v < -0.4) && out.iter().any(|&v| v > 0.4));
        out
    };
    let samples = render(1);
    assert_eq!(samples.len(), 308);
    assert_eq!(samples, render(128));
}

#[test]
fn cabinet_gain_preserves_dac_statistics_and_survives_cold_reset() {
    fn render(board: &mut Dcs, level: u16) -> Vec<f32> {
        board.cpu.idle = true;
        board.control[31] = 0x800;
        board.control[15] = 2;
        board.control[17] = 9;
        board.cpu.index[0] = 0x1001;
        board.cpu.modify[0] = 1;
        board.cpu.length[0] = 8;
        board.data[0x1000..0x1008].fill(level);
        board.start_transmit();
        board.advance(12800);
        board.take_audio_at(48000)
    }

    let mut board = synthetic_board();
    let raw = render(&mut board, 1024);
    assert_eq!(board.audio_stats().peak, 1024);
    board.reset();
    board.set_playback_gain(8.);
    let loud = render(&mut board, 0x4000);
    assert!(loud.iter().any(|sample| *sample > 0.8));
    assert!(loud.iter().all(|sample| sample.abs() < 0.891));

    board.reset();
    let calibrated = render(&mut board, 1024);
    assert_eq!(board.audio_stats().peak, 1024);
    assert_eq!(calibrated.len(), raw.len());
    assert!(calibrated.iter().any(|sample| *sample > 0.24));
    for (sample, original) in calibrated.iter().zip(raw) {
        assert!((sample - 8. * original).abs() < 1e-6);
    }
}

#[test]
fn sport_snapshots_quarters_and_interrupts_on_the_next_wrap() {
    let mut board = synthetic_board();
    board.cpu.idle = true;
    board.control[31] = 0x800;
    board.control[15] = 2;
    board.control[17] = 9;
    board.cpu.index[0] = 0x1001;
    board.cpu.modify[0] = 1;
    board.cpu.length[0] = 8;
    board.data[0x1000..0x1008].fill(12);
    board.start_transmit();
    assert_eq!(board.cpu.index[0], 0x1004);
    board.data[0x1000..0x1008].fill(34);
    let quarter = 64 * 2;
    board.advance(quarter);
    assert_eq!(board.audio_stats().nonzero, 0);
    assert_eq!(board.cpu.index[0], 0x1006);
    board.advance(quarter);
    assert_eq!(board.audio_stats().peak, 12);
    assert_eq!(board.cpu.index[0], 0x1000);
    assert_eq!(board.cpu.pending & 4, 0);
    board.advance(quarter);
    assert_eq!(board.audio_stats().peak, 34);
    assert_eq!(board.cpu.index[0], 0x1002);
    assert_eq!(board.cpu.pending & 4, 4);
}

#[test]
fn host_reset_drains_the_dac_and_holds_its_level_until_cold_reset() {
    let mut board = synthetic_board();
    board.cpu.idle = true;
    board.control[31] = 0x800;
    board.control[15] = 2;
    board.control[17] = 9;
    board.cpu.index[0] = 0x1001;
    board.cpu.modify[0] = 1;
    board.cpu.length[0] = 8;
    board.data[0x1003] = 0x4000;
    board.start_transmit();
    board.host_reset();
    board.cpu.idle = true;
    board.advance(6400);
    let audio = board.take_audio_at(48000);
    assert!((audio.last().unwrap() - 0.5).abs() < 1e-5);
    assert_eq!(board.audio_stats().samples, 0);
    board.reset();
    board.cpu.idle = true;
    board.advance(6400);
    assert!(board.take_audio_at(48000).iter().all(|v| *v == 0.));
}

#[test]
fn parallel_mac_consumes_old_operands_before_fetching_both_next_words() {
    let mut board = synthetic_board();
    board.cpu.core.data[2] = 0x4000; // MX0 = +0.5
    board.cpu.core.data[6] = 0xc000; // MY0 = -0.5
    board.cpu.set_index(0, 0x1000);
    board.cpu.set_index(4, 0x1100);
    board.data[0x1000] = 0x1234;
    board.program[0x1100] = 0x56789a;
    // MR = MX0 * MY0 (SS), MX0 = DM(I0,M0), MY0 = PM(I4,M4).
    board.program[0] = 0xe88000;
    board.step();
    assert_eq!(board.cpu.core.accumulator(), -0x2000_0000);
    assert_eq!(board.cpu.core.data[2], 0x1234);
    assert_eq!(board.cpu.core.data[6], 0x5678);
    assert_eq!(board.cpu.extension, 0x9a);
}

#[test]
fn saturated_alu_preserves_overflow_and_tracks_the_direction_of_clipping() {
    let mut cpu = Cpu::default();
    cpu.set_mode(8);
    for (left, right, expected) in [(0x7fff, 1, 0x7fff), (0x8000, 0xffff, 0x8000)] {
        cpu.core.data[0] = left;
        cpu.core.data[4] = right;
        cpu.compute(0x22600f, false); // AR = AX0 + AY0
        assert_eq!(cpu.core.data[10], expected);
        assert_ne!(cpu.flags & 4, 0);
    }
}

#[test]
fn host_reset_preserves_dac_statistics_until_power_cycle() {
    let mut board = synthetic_board();
    board.command(0x80);
    board.command(0x42);
    board.cpu.core.data[0] = 0xabcd;
    board.cpu.set_index(3, 0x1234);
    board.cpu.push(0x90);
    board.store_data(0x3200, 8);
    board.send_reply(0x79);
    board.host_reset();
    assert_eq!(board.cpu.core.data[0], 0xabcd);
    assert_eq!(board.cpu.index[3], 0x1234);
    assert!(board.cpu.calls.is_empty());
    assert_eq!(board.read_data(0x3200), 8);
    assert_eq!(board.status(), 0x80);
    assert_eq!(board.read_reply(), 0x79);
    assert_eq!(board.audio_stats().commands, 2);
    assert_eq!(board.audio_stats().overruns, 1);
    assert_eq!(board.audio_stats().resets, 1);
    assert!(!board.command_ready);
    board.reset();
    assert_eq!(board.audio_stats(), AudioStats::default());
}

#[test]
fn incomplete_sound_sets_are_reported_without_breaking_cpu_only_loads() {
    assert!(Dcs::from_images("afm_113b", vec![]).unwrap().is_none());
    let images = vec![("afm_s2.l1".to_string(), vec![0; 0x100000])];
    assert!(matches!(Dcs::from_images("afm_113b",images),Err(e) if e.contains("afm_s3.l1")));
}

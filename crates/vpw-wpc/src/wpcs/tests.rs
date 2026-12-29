use super::*;
use crate::{Asic, registers};

fn test_board() -> Box<Wpcs> {
    // A minimal 6809 program enables IRQ and waits. Its IRQ handler copies
    // the command to both the DAC and the reply latch, then returns.
    let mut chip = vec![0; 0x80000];
    chip[0x7c000..0x7c008].copy_from_slice(&[0x10, 0xce, 0x1f, 0xff, 0x1c, 0xef, 0x20, 0xfe]);
    chip[0x7c010..0x7c01a].copy_from_slice(&[0xb6, 0x30, 0, 0xb7, 0x28, 0, 0xb7, 0x3c, 0, 0x3b]);
    chip[0x7fff8..0x7fffa].copy_from_slice(&[0xc0, 0x10]);
    chip[0x7fffe..].copy_from_slice(&[0xc0, 0]);
    let images = [("tafu18l1.rom".to_owned(), chip)];
    Wpcs::from_images("taf_l7", &images, 48000)
        .unwrap()
        .unwrap()
}

#[test]
fn host_command_reaches_the_firmware_and_only_reading_data_acknowledges_the_reply() {
    let mut asic = Asic::new();
    asic.wpcs = Some(test_board());
    asic.reset();
    asic.write(registers::SND_CTRL, 0);
    asic.advance_timer(100);
    assert_eq!(asic.read(registers::SND_CTRL), 0);
    asic.write(registers::SND_DATA, 0xd8);
    asic.advance_timer(2000);
    assert_eq!(asic.read(registers::SND_CTRL), 1);
    assert_eq!(asic.read(registers::SND_CTRL), 1);
    assert_eq!(asic.read(registers::SND_DATA), 0xd8);
    asic.advance_timer(2000);
    assert_eq!(asic.read(registers::SND_CTRL), 0);
    let board = asic.wpcs.as_mut().unwrap();
    assert!(!board.bus.devices.irq);
    assert!(board.take_audio().iter().any(|sample| *sample > 0.1));
    board.reset();
    assert_eq!(board.produced, 0);
    assert!(board.take_audio().is_empty());
}

#[test]
fn speech_uses_only_rising_edges_and_volume_stops_at_both_limits() {
    let mut board = test_board();
    let bus = &mut board.bus;
    bus.write(0x3400, 0);
    bus.write(0x2c00, 0);
    let step = bus.devices.speech.step_size();
    assert!(step > 0.0);
    bus.write(0x2c00, 0);
    assert_eq!(bus.devices.speech.step_size(), step);
    bus.write(0x3800, 3);
    assert_eq!(bus.devices.volume, Some(0));
    for _ in 0..300 {
        bus.write(0x3800, 1);
    }
    bus.write(0x3800, 2);
    assert_eq!(bus.devices.volume, Some(255));
}

#[test]
fn output_is_independent_of_the_host_step_size() {
    let mut board = test_board();
    board.advance(100);
    board.command(0xe0);
    board.advance(20000);
    let samples = board.take_audio();
    board.reset();
    board.advance(100);
    board.command(0xe0);
    for _ in 0..4000 {
        board.advance(5);
    }
    assert_eq!(board.take_audio(), samples);
}

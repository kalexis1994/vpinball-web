use super::*;
use vpw_arm7::Bus;

fn board() -> Sam {
    Sam::new(vec![0; 0x1ca8e50], None).unwrap()
}

fn send_dac_word(bus: &mut Memory, word: u16) {
    bus.write32(0xffff0000, 0x38);
    bus.write32(0xffff0010, 0x38);
    bus.write32(0xffff0034, 0x38);
    for bit in (0..=16).rev() {
        let pin = if u32::from(word) & (1 << bit) == 0 {
            0xffff0034
        } else {
            0xffff0030
        };
        bus.write32(pin, 0x20);
        bus.write32(0xffff0030, 0x10);
        bus.write32(0xffff0034, 0x10);
    }
    bus.write32(0xffff0030, 8);
}

#[test]
fn pcm1755_obeys_lane_order_attenuation_and_independent_mutes() {
    let mut sam = board();
    let bus = &mut sam.memory;
    send_dac_word(bus, 0x10ff);
    send_dac_word(bus, 0x11c0);
    let mut measure = |command| {
        send_dac_word(bus, command);
        for _ in 0..96 {
            bus.write16(0x0109f000, 0x8000);
            bus.write16(0x0109f002, 0x2000);
        }
        bus.audio.advance(160_000);
        let frames = bus.audio.take_stereo();
        assert_eq!(frames.len(), 192);
        frames[150].map(|v| (v * 100.).round() as i32)
    };
    assert_eq!(measure(0x1200), [25, -50]);
    assert_eq!(measure(0x1201), [0, -50]);
    assert_eq!(measure(0x1302), [0, 0]);
    assert_eq!(measure(0x1200), [25, 0]);
    assert_eq!(measure(0x1080), [0, 0]);
    assert_eq!(sam.audio_stats().written, 480);
}

#[test]
fn audio_queue_tracks_the_firmware_interrupt_rate_without_losing_bursts() {
    let mut audio = super::audio::Audio::default();
    let mut elapsed = 0;
    for interrupt in 1..=u64::from(FIQ_HZ) * 3 {
        for _ in 0..6 {
            audio.write(false, 0x1234);
            audio.write(true, 0x5678);
        }
        let next = interrupt * u64::from(CLOCK) / u64::from(FIQ_HZ);
        audio.advance(next - elapsed);
        elapsed = next;
        if interrupt % 100 == 0 {
            audio.take_stereo();
        }
    }
    assert_eq!(audio.stats().written, 72144);
    assert_eq!(audio.stats().played, 72000);
    assert_eq!(audio.stats().dropped, 0);
}

#[test]
fn boot_ram_remaps_without_overwriting_work_ram_or_nvram() {
    let mut sam = board();
    let bus = &mut sam.memory;
    bus.write32(0x300010, 0x12345678);
    bus.write32(0x1000010, 0x456789ab);
    assert_eq!(bus.read32(0x2100000), u32::MAX);
    bus.write32(0x2100000, 0xdeadbeef);
    assert_eq!(bus.read32(0x10), 0);
    bus.write32(0xffe00020, 1);
    assert_eq!(bus.read32(0x10), 0x12345678);
    assert_eq!(bus.read32(0x1000010), 0x456789ab);
    assert_eq!(bus.read32(0x2100000), 0xdeadbeef);
}

#[test]
fn matrix_pairs_and_dedicated_contacts_are_active_low() {
    let mut sam = board();
    sam.set_switch(16, true);
    sam.set_switch(21, true);
    sam.set_switch(65, true);
    sam.set_switch(84, true);
    sam.set_switch(-7, true);
    let bus = &mut sam.memory;
    assert_eq!(bus.read16(0x1100000), 0x7fff);
    bus.write16(0x1100008, 2);
    assert_eq!(bus.read16(0x1100000), 0xffef);
    assert_eq!(bus.read16(0x1100002), 0xfcfe);
    assert_eq!(bus.read16(0x1100004), 0x7ffe);
    assert!(!sam.set_switch(89, true));
}

#[test]
fn output_drivers_keep_distinct_bytes_and_refresh_lamps() {
    let mut sam = board();
    let bus = &mut sam.memory;
    bus.write32(0x2400020, 0x12345678);
    assert_eq!(bus.outputs.coils, 0x12347856);
    bus.write16(0x2400028, 0x200);
    bus.write8(0x240002a, 0x80);
    bus.outputs.finish_lamp_scan();
    assert!(bus.outputs.lamp(73));
    bus.outputs.finish_lamp_scan();
    assert!(!bus.outputs.lamp(73));
    bus.write16(0x1100020, 1);
    bus.write16(0x1100022, 2);
    bus.write8(0x1081000, 0xf0);
    bus.write8(0x1082000, 15);
    assert_eq!(sam.dmd()[0], 255);
}

#[test]
fn idle_loops_stop_at_the_same_interrupt_boundaries() {
    let mut fast = board();
    let mut reference = board();
    for sam in [&mut fast, &mut reference] {
        sam.memory.write32(0, 0xeaff_fffe); // ARM B .
        sam.cpu.cpsr &= !0x40;
        sam.memory.write32(0x1c, 0xeaff_fffe);
    }
    for seconds in [0.00003, 0.0002, 0.00027, 0.001, 0.014] {
        fast.run_slice(seconds, true);
        reference.run_slice(seconds, false);
        assert!(fast.cpu == reference.cpu);
        assert_eq!(fast.fast_phase, reference.fast_phase);
        assert_eq!(fast.mains_phase, reference.mains_phase);
        assert_eq!(fast.cycles_due, reference.cycles_due);
    }
}

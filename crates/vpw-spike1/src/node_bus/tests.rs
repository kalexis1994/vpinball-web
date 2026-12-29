use super::*;
use arm32_cpu::Memory;

fn frame(node: u8, command: u8, payload: &[u8], reply_length: u8) -> Vec<u8> {
    let mut packet = vec![node | 0x80, (payload.len() + 2) as u8, command];
    packet.extend_from_slice(payload);
    packet.push(checksum(&packet));
    packet.push(reply_length);
    packet
}

#[test]
fn packed_lamp_updates_and_extended_channel_runs_can_share_one_bus() {
    let mut bus = NodeBus {
        packed_leds: true,
        ..Default::default()
    };
    let mut memory = AddressSpace::new(0x9000);
    bus.write(&mut memory, &frame(2, 0x85, &[12], 0), 0, 10);
    bus.write(&mut memory, &frame(2, 0xc0, &[65, 0, 0, 123], 0), 1000, 10);
    assert_eq!(bus.light(2, 12, 2000), 255);
    assert_eq!(bus.light(2, 65, 2000), 123);
    assert_eq!(bus.stats.rejected, 0);
}

#[test]
fn both_sdk_layouts_resolve_the_input_used_by_the_compiled_switch_map() {
    let mut memory = AddressSpace::new(0x9000);
    let symbols = BTreeMap::from([
        ("g_node_data", (0x1000, 8)),
        ("g_smap_cab", (0x2000, 0x54 + 8 * 64)),
    ]);
    memory.w32(0x1000, 2);
    memory.w32(0x1004, 0x2000);
    memory.w32(0x2000 + 21 * 8, 0x11);
    memory.w32(0x2004 + 21 * 8, 2);
    memory.w16(0x3008, 146);
    for (a, b, c) in [(7, 1, 22), (22, 7, 1)] {
        memory.w16(0x3012, a);
        memory.w16(0x3014, b);
        memory.w16(0x3016, c);
        let devices = devices::decode(&mut memory, &symbols, &[0x3000], &[2]);
        let input = devices[0];
        assert_eq!((input.kind, input.node, input.position), (7, 2, 21));
    }
}

#[test]
fn serializes_replies_and_flushes_only_delivered_bytes() {
    let mut bus = NodeBus {
        bridge_version: [0, 52, 0],
        order: vec![4, 1],
        ..Default::default()
    };
    let mut memory = AddressSpace::new(0x9000);
    bus.write(&mut memory, &[3, 0], 100, 10);
    assert_eq!(bus.sent_ns, 120);
    assert_eq!(bus.available(149), 0);
    assert_eq!(bus.available(150), 3);
    bus.write(&mut memory, &[0], 110, 10);
    assert_eq!(bus.sent_ns, 160);
    assert_eq!(bus.read(150, &mut memory, 0x1000, 2), 2);
    assert_eq!(memory.r16(0x1000), 0x3400);
    bus.flush(160);
    assert_eq!(bus.arrival(), Some(170));
    assert_eq!(bus.read(170, &mut memory, 0, 1), -14);
    assert_eq!(bus.read(170, &mut memory, 0x1000, 1), 1);
    assert_eq!(memory.r8(0x1000), 4);
    for expected in [1, 0, 4] {
        bus.write(&mut memory, &[0], 170, 10);
        assert_eq!(bus.read(bus.free_ns, &mut memory, 0x1000, 1), 1);
        assert_eq!(memory.r8(0x1000), expected);
    }
}

#[test]
fn rejects_truncation_and_bad_checksum_before_side_effects() {
    let mut memory = AddressSpace::new(0x9000);
    let mut bus = NodeBus::default();
    let mut query = frame(8, 0xff, &[], 10);
    for end in 0..query.len() {
        bus.write(&mut memory, &query[..end], 0, 10);
    }
    query[3] ^= 1;
    bus.write(&mut memory, &query, 0, 10);
    assert_eq!(bus.stats.received, 0);
    assert_eq!(bus.arrival(), None);
    query[3] ^= 1;
    bus.write(&mut memory, &query, 0, 10);
    assert_eq!(bus.read(bus.free_ns, &mut memory, 0x1000, 10), 10);
    assert_eq!(memory.r32(0x1000), 1);
    assert_eq!(memory.r16(0x1008), 0xff);
}

#[test]
fn input_sampling_latches_short_pulses_and_honors_polarity() {
    let mut bus = NodeBus::default();
    bus.board(1).active_high = 2;
    bus.set_switch(1, 0, true, 0);
    bus.set_switch(1, 0, false, 10);
    assert_eq!(bus.board(1).wire()[0], 0xfc);
    assert_eq!(bus.board(1).wire()[0], 0xfd);
    bus.set_switch(1, 1, true, 20);
    assert_eq!(bus.board(1).wire()[0], 0xff);
}

#[test]
fn flipper_reflex_responds_to_eos_release_and_holdoff() {
    let mut bus = NodeBus::default();
    let mut config = [0; 23];
    config[..6].copy_from_slice(&[3, 255, 20, 0, 60, 0]);
    config[11] = 30;
    config[17] = 0x40;
    config[18] = 0x41;
    assert!(bus.board(1).driver(0x41, &config, 0));
    bus.set_switch(1, 0, true, 0);
    assert_eq!(bus.coil(1, 3, 0), 255);
    bus.set_switch(1, 1, true, 5_000_000);
    assert_eq!(bus.coil(1, 3, 5_000_000), 60);
    bus.set_switch(1, 0, false, 6_000_000);
    assert_eq!(bus.coil(1, 3, 6_000_000), 0);
    bus.set_switch(1, 0, true, 7_000_000);
    assert_eq!(bus.coil(1, 3, 7_000_000), 0);
}

#[test]
fn suppresses_diagnostic_pulses_and_masks_drivers() {
    let mut bus = NodeBus::default();
    for (ms, mask, expected) in [(1, 0, 0), (16, 1, 0), (16, 0, 220)] {
        bus.board(8).coil_mask = mask;
        assert!(
            bus.board(8)
                .driver(0x40, &[0, 220, ms, 0, 0, 0, 0, 0, 0], 0)
        );
        assert_eq!(bus.coil(8, 0, 1), expected);
    }
    assert_eq!(bus.coil(8, 0, 16_000_000), 0);
}

#[test]
fn packed_and_contiguous_led_commands_update_atomically() {
    let mut lights = lights::Lights::default();
    lights.packed(0x92, &[0x80, 0, 3, 200, 100, 2], 0).unwrap();
    assert_eq!(lights.level(0, 16_000_000), 100);
    assert_eq!(lights.level(1, 16_000_000), 50);
    assert!(lights.packed(0xa2, &[1, 2], 16_000_000).is_none());
    assert_eq!(lights.level(1, 32_000_000), 100);
    lights.mask(&[2]);
    assert_eq!(lights.level(1, 32_000_000), 0);
    lights.run(0xc0, &[80, 0, 255, 0, 150, 1, 70], 0).unwrap();
    assert_eq!(lights.level(80, 0), 150);
    assert_eq!(lights.level(81, 0), 70);
}

#[test]
fn stepper_tracks_a_full_sweep_reversal_and_home_switch_on_guest_time() {
    let mut bus = NodeBus::default();
    let mut mem = AddressSpace::new(0x9000);
    let mut send =
        |cmd, data: &[u8], reply, ms| bus.command(&mut mem, 9, cmd, data, reply, ms * 1_000_000u64);
    send(0x32, &[1, 20, 0, 0, 0, 3], 0, 0u64);
    assert_eq!(send(0x11, &[], 10, 0)[0], 0xf7);
    send(0x31, &[1, 20, 0, 2], 0, 0);
    assert_eq!(send(0x39, &[], 7, 12), [6, 0, 0, 0, 2]);
    assert_eq!(send(0x11, &[], 10, 12)[0], 0xff);
    send(0x31, &[1, 4, 128, 1], 0, 12);
    assert_eq!(send(0x39, &[], 7, 14), [4, 0, 4, 0, 4]);
    send(0x34, &[1, 1], 0, 14);
    assert_eq!(send(0x39, &[], 7, 110), [0, 0, 0, 0, 4]);
    assert_eq!(send(0x11, &[], 10, 110)[0], 0xf7);
}

#[test]
fn insert_loops_and_stop_freezes_the_current_frame() {
    let mut insert = insert::Insert::default();
    let period = 781250;
    assert!(insert.command(
        &[
            0x98, 0, 1, 0, 0, 0, 10, 0, 0, 0, 1, 0, 2, 0, 0, 0, 3, 0, 0, 0, 1, 0
        ],
        0
    ));
    assert_eq!(insert.frame(3 * period), Some(2));
    assert_eq!(insert.frame(5 * period), Some(4));
    assert!(insert.command(&[0xb8], 6 * period));
    assert_eq!(insert.frame(80 * period), Some(5));
}

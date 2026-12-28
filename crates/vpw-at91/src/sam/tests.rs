use super::*;
use vpw_arm7::Bus;

fn board() -> Sam {
    Sam::new(vec![0; 0x1ca8e50], None).unwrap()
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

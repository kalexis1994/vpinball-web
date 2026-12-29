use super::*;
use arm32_cpu::Memory;

#[test]
fn dsp_products_select_signed_halves_and_preserve_sticky_overflow() {
    let mut user = User {
        regs: [0; 16],
        cpsr: CARRY,
    };
    user.regs[0] = 0xfffe_0003;
    user.regs[1] = 0x0004_fffb;
    user.regs[2] = i32::MAX as u32;
    // SMLATB combines -2 and -5 with the accumulator.
    assert!(user.signed_multiply(0xe103_21a0));
    assert_eq!(user.regs[3], (i32::MAX as u32) + 10);
    assert_eq!(user.cpsr, CARRY | (1 << 27));
    assert!(user.signed_multiply(0xe163_01e0)); // SMULTT
    assert_eq!(user.regs[3] as i32, -8);
    assert_eq!(user.cpsr, CARRY | (1 << 27));
    user.regs[2] = 1;
    user.regs[3] = 0;
    assert!(user.signed_multiply(0xe143_2180)); // SMLALBB
    assert_eq!(user.regs[2] as i32, -14);
    assert_eq!(user.regs[3], u32::MAX);
    user.regs[0] = 0x0001_8000;
    assert!(user.signed_multiply(0xe123_01e0)); // SMULWT
    assert_eq!(user.regs[3], 6);
    assert!(user.signed_multiply(0xe123_21c0)); // SMLAWT
    assert_eq!(user.regs[3] as i32, -8);
}

#[test]
fn conditional_smlawb_reads_operands_before_overwriting_the_source() {
    let mut memory = AddressSpace::new(0x4000);
    let mut user = User {
        regs: [0; 16],
        cpsr: 0,
    };
    user.regs[1] = 0x0001_8002;
    user.regs[2] = 9;
    // SMLAWBHI r1, r1, r1, r2. HI requires C set and Z clear.
    assert!(user.execute(0x8121_2181, &mut memory));
    assert_eq!(user.regs[1], 0x0001_8002);
    user.cpsr = CARRY;
    assert!(user.execute(0x8121_2181, &mut memory));
    assert_eq!(
        user.regs[1] as i32,
        ((98_306_i64 * -32_766) >> 16) as i32 + 9
    );
    assert_eq!(user.cpsr, CARRY);
}

#[test]
fn resident_stack_access_respects_page_and_stack_boundaries() {
    use crate::memory::{PAGE, STACK_TOP};
    let mut memory = AddressSpace::new(0x4000);
    let boundary = STACK_TOP - PAGE;
    memory.store_word(boundary, 0x1234_5678);
    assert_eq!(memory.resident_word(boundary), Some(0x1234_5678));
    memory.w16(boundary - 1, 0xabcd);
    assert_eq!(memory.r16(boundary - 1), 0xabcd);
    assert_eq!(memory.load_word(boundary), 0x1234_56ab);
    assert_eq!(memory.fault, None);
    memory.w16(STACK_TOP - 1, 0x5678);
    assert_eq!(memory.r8(STACK_TOP - 1), 0x78);
    assert_eq!(memory.fault, Some(STACK_TOP));
}

// Compare every user register and the data page against the dependency.
// Reuse memory so writes from earlier operations also feed later loads.
#[test]
fn common_encodings_match_single_stepping() {
    let mut fast = AddressSpace::new(0x4000);
    let mut slow = AddressSpace::new(0x4000);
    let mut seed = 0x5959_aadd_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed
    };
    let mut count = 0;
    for i in 0..20_000 {
        let mut cpu = Cpu::new();
        for r in 0..15 {
            cpu.reg_set(Mode::User, r, next());
        }
        cpu.reg_set(Mode::User, 0, 0x2800 + (i & 3));
        cpu.reg_set(Mode::User, 1, 4);
        cpu.reg_set(Mode::User, reg::PC, 0x1000);
        cpu.reg_set(Mode::User, reg::CPSR, (next() & 0xf000_0000) | 0x10);
        let condition = if i % 2 == 0 { 14 } else { (i / 2) % 15 };
        let bits = next();
        let opcode = (condition << 28)
            | match i % 21 {
                0 => 0x0a00_0000 | (bits & 0x01ff_ffff),
                1 => 0x012f_ff11,
                2 => 0x0800_0000 | (bits & 0x01b0_7ffe),
                3 => 0x0400_2000 | (bits & 0x01f0_00ff),
                4 => 0x0600_2001 | (bits & 0x01f0_0180),
                5..=7 => 0x0200_0000 | (bits & 0x01ff_efff),
                8 => 0x0002_4395 | (bits & 0x0030_0000), // MUL, MLA
                9 => 0x0082_4395 | (bits & 0x0070_0000), // long multiply
                10 => 0x01c0_20b0 | (bits & 0x0130_0f0f), // LDRH, STRH
                11 => 0x01d0_20d0 | (bits & 0x0120_0f2f), // signed transfers
                12 => 0x01c0_20d0 | (bits & 0x0020_0f28), // LDRD, STRD
                13 => 0x0190_20b1 | (bits & 0x0020_0040), // register offset
                14 => 0x016f_2f13,                       // CLZ
                15 => 0x01a0_2413 | (bits & 0x60),       // register-shifted MOV
                16 => 0x0185_2413 | (bits & 0x60),       // register-shifted ORR
                _ => bits & 0x01ff_efef,
            };
        // arm32_cpu does not implement ARMv5TE DSP products. Their expected
        // values are checked independently above and in the process tests.
        if is_signed_multiply(opcode) {
            continue;
        }
        fast.w32(0x1000, opcode);
        slow.w32(0x1000, opcode);
        let mut expected = cpu;
        if run(&mut cpu, &mut fast, 1).executed == 0 {
            continue;
        }
        count += 1;
        assert!(expected.step(&mut slow));
        for register in 0..=reg::CPSR {
            assert_eq!(
                cpu.reg_get(Mode::User, register),
                expected.reg_get(Mode::User, register),
                "instruction {opcode:08x}, r{register}"
            );
        }
        assert_eq!(fast.fault, slow.fault);
        if matches!(i % 21, 2..=4 | 10..=13) {
            for addr in (0x26f0..0x2920).step_by(4) {
                assert_eq!(
                    fast.r32(addr),
                    slow.r32(addr),
                    "instruction {opcode:08x} at {addr:x}"
                );
            }
        }
    }
    assert!(count > 16_000);
}

#[test]
fn a_store_replaces_the_next_instruction_and_unmap_invalidates_resident_words() {
    let mut memory = AddressSpace::new(0x4000);
    let mut cpu = Cpu::new();
    cpu.reg_set(Mode::User, reg::CPSR, 0x10);
    cpu.reg_set(Mode::User, reg::PC, 0x1000);
    cpu.reg_set(Mode::User, 0, 0x1004);
    cpu.reg_set(Mode::User, 1, 0xe3a0_202a); // mov r2, #42
    memory.w32(0x1000, 0xe580_1000); // str r1,[r0]
    memory.w32(0x1004, 0xe3a0_2001);
    assert_eq!(run(&mut cpu, &mut memory, 2).executed, 2);
    assert_eq!(cpu.reg_get(Mode::User, 2), 42);
    let page = memory.map_anonymous(4096).unwrap();
    memory.store_word(page, 1234);
    assert_eq!(memory.load_word(page), 1234);
    memory.unmap(page, 4096).unwrap();
    assert_eq!(memory.load_word(page), 0);
    assert_eq!(memory.fault, Some(page));
}

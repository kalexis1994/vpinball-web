use vpw_spike1::{Process, Stop, find};

fn program(code: &[u32], thumb: bool) -> Vec<u8> {
    // Single executable PT_LOAD including the ELF header, with a zero-filled tail.
    let mut bytes = vec![0; 0x100];
    for instruction in code {
        bytes.extend(instruction.to_le_bytes());
    }
    bytes[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
    let size = bytes.len() as u32;
    for (at, value) in [
        (16, 0x0028_0002u32),
        (20, 1),
        (24, 0x8100 | u32::from(thumb)),
        (28, 52),
        (40, 0x0020_0034),
        (44, 1),
        (52, 1),
        (60, 0x8000),
        (68, size),
        (72, 4096),
        (76, 5),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn load(bytes: &[u8]) -> Process<'static> {
    Process::load(find("GBUST_117H").unwrap(), bytes).unwrap()
}

#[test]
fn signed_halfword_product_includes_the_image_header_before_allocating() {
    let bytes = program(
        &[
            0xe3a0_0080, // width = 128
            0xe3a0_2020, // height = 32
            0xe3a0_300d, // header = 13
            0xe100_3280, // smlabb r0, r0, r2, r3
            0xef90_00f8, // exit_group
        ],
        false,
    );
    for fast in [true, false] {
        let mut guest = load(&bytes);
        guest.set_fast_arm(fast);
        assert_eq!(guest.run(5), Stop::Exit(128 * 32 + 13));
    }
}

#[test]
fn clone_sets_child_tls_and_exit_wakes_parent_waiting_on_tid() {
    let mut guest = load(&program(
        &[
            0xe59f_0040, // ldr r0,[pc,#64] (clone flags)
            0xe24d_1040, // sub r1,sp,#64
            0xe24d_2008, // sub r2,sp,#8 (parent tid)
            0xe3a0_302a, // mov r3,#42 (child TLS)
            0xe1a0_4002, // mov r4,r2 (child clear_tid)
            0xef90_0078, // clone
            0xe350_0000, // cmp r0,#0
            0x0a00_0005, // beq child
            0xe1a0_2000, // mov r2,r0 (expected tid)
            0xe1a0_0004, // mov r0,r4 (futex address)
            0xe3a0_1000, // mov r1,#0 (FUTEX_WAIT)
            0xe3a0_3000, // mov r3,#0 (no timeout)
            0xef90_00f0, // futex
            0xef90_00f8, // exit_group with the wait result
            0xe28f_e000, // child: add lr,pc,#0
            0xe59f_f008, // ldr pc,[pc,#8] (get_tls)
            0xe350_002a, // cmp r0,#42
            0x0f90_0001, // exit on success, clearing the tid
            0x0039_0100, // CLONE_VM|THREAD|SETTLS|PARENT_SETTID|CHILD_CLEARTID
            0xffff_0fe0,
        ],
        false,
    ));
    assert_eq!(guest.run(100), Stop::Exit(0));
    assert_eq!(guest.threads_created(), 2);
    assert_eq!(guest.syscalls(), 4);
}

#[test]
fn futex_timeout_advances_idle_cycles_without_executing_instructions() {
    let mut guest = load(&program(
        &[
            0xe24d_0010, // sub r0,sp,#16 (zero word)
            0xe28f_3004, // add r3,pc,#4 (timespec)
            0xef90_00f0, // FUTEX_WAIT
            0xef90_0001, // exit with the wait result
            0,
            1_000_000,
        ],
        false,
    ));
    assert_eq!(guest.run(400_000), Stop::Budget);
    assert_eq!(guest.instructions(), 3);
    assert_eq!(guest.run(10), Stop::Exit(-110));
    assert_eq!(guest.instructions(), 4);
}

#[test]
fn arm_linux_stack_runs_across_slices_and_exit_is_final() {
    let mut guest = load(&program(
        &[
            0xe59d_0000, // ldr r0, [sp] (argc)
            0xe59d_1004, // ldr r1, [sp, #4] (argv[0])
            0xe5d1_2000, // ldrb r2, [r1]
            0xe080_0002, // add r0, r0, r2
            0xe3a0_7001, // mov r7, #__NR_exit
            0xef00_0000, // svc 0
        ],
        false,
    ));
    assert_eq!(guest.run(0), Stop::Budget);
    assert_eq!(guest.run(3), Stop::Budget);
    assert_eq!(guest.pc(), 0x810c);
    assert_eq!(guest.run(3), Stop::Exit(1 + b'/' as i32));
    assert_eq!(guest.run(5), Stop::Exit(48));
    assert_eq!((guest.instructions(), guest.syscalls()), (6, 1));
}

#[test]
fn thumb_returns_from_getpid_and_calls_exit() {
    // movs r7,#20; svc 0; movs r7,#1; svc 0
    let mut guest = load(&program(&[0xdf00_2714, 0xdf00_2701], true));
    assert_eq!(guest.run(4), Stop::Exit(100));
    assert_eq!(guest.syscalls(), 2);
}

#[test]
fn guest_tls_helper_and_old_abi_return_to_user_mode() {
    let mut guest = load(&program(
        &[
            0xe3a0_002a, // mov r0,#42
            0xef9f_0005, // set_tls
            0xe3a0_0000, // mov r0,#0
            0xe28f_e000, // add lr,pc,#0
            0xe59f_f000, // ldr pc,[pc]
            0xef90_0001, // exit(r0)
            0xffff_0fe0, // __kuser_get_tls
        ],
        false,
    ));
    assert_eq!(guest.run(20), Stop::Exit(42));
}

#[test]
fn loops_invalid_pointers_and_unknown_calls_stop_predictably() {
    let mut guest = load(&program(&[0xeaff_fffe], false));
    assert_eq!(guest.run(1000), Stop::Budget);
    assert_eq!(guest.instructions(), 1000);
    let mut guest = load(&program(&[0xe590_0000], false));
    assert_eq!(
        guest.run(1),
        Stop::MemoryFault {
            pc: 0x8100,
            address: 0
        }
    );
    let mut guest = load(&program(&[0xef90_0123], false));
    assert_eq!(
        guest.run(1),
        Stop::UnsupportedCall {
            pc: 0x8100,
            number: 0x123
        }
    );
}

#[test]
fn malformed_segments_and_truncated_headers_are_rejected() {
    let bytes = program(&[0xef90_0001], false);
    let game = find("primus_103").unwrap();
    for len in 0..bytes.len() {
        assert!(Process::load(game, &bytes[..len]).is_err());
    }
    for (at, value) in [
        (28, u32::MAX),
        (52, 3),
        (60, u32::MAX),
        (68, 8192),
        (72, 1),
        (76, 4),
        (24, 0x8ffc),
    ] {
        let mut bad = bytes.clone();
        bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
        assert!(Process::load(game, &bad).is_err());
    }
}

use super::*;
use crate::clock::Clock;
use crate::find;

fn fixture() -> (Descriptors, AddressSpace<'static>) {
    (
        Descriptors::new(find("gbust_117h").unwrap()),
        AddressSpace::new(0x10000),
    )
}

fn open(fds: &mut Descriptors, mem: &mut AddressSpace, name: &str, flags: u32) -> u32 {
    mem.write(0x1000, format!("{name}\0").as_bytes());
    fds.path_call(5, [0x1000, flags, 0, 0, 0, 0], mem).unwrap() as u32
}

#[test]
fn vectored_pipe_io_returns_partial_progress_before_blocking() {
    let (mut fds, mut mem) = fixture();
    let clock = Clock::new();
    fds.call(42, [0x1000, 0, 0, 0, 0, 0], &mut mem).unwrap();
    let reader = mem.r32(0x1000);
    let writer = mem.r32(0x1004);
    mem.write(0x4000, b"abcd");
    for i in 0..2 {
        mem.w32(0x2000 + i * 8, 0x4000 + i * 2);
        mem.w32(0x2004 + i * 8, 2);
    }
    let write = [writer, 0x2000, 2, 0, 0, 0];
    assert_eq!(
        fds.transfer_vectors(146, write, &mut mem, &clock)
            .unwrap()
            .ok(),
        Some(4)
    );
    mem.w32(0x2000, 0x5000);
    mem.w32(0x2004, 4);
    let read = [reader, 0x2000, 2, 0, 0, 0];
    assert_eq!(
        fds.transfer_vectors(145, read, &mut mem, &clock)
            .unwrap()
            .ok(),
        Some(4)
    );
    assert_eq!(mem.r32(0x5000), u32::from_le_bytes(*b"abcd"));
    assert!(matches!(
        fds.transfer_vectors(145, read, &mut mem, &clock),
        Some(Err(_))
    ));
}

#[test]
fn random_device_is_not_a_terminal_and_follows_the_guest_clock() {
    let (mut fds, mut mem) = fixture();
    let mut clock = Clock::new();
    clock.cycles = 1;
    for path in ["/dev/urandom", "/dev/random"] {
        let fd = open(&mut fds, &mut mem, path, 0);
        assert_eq!(fds.ioctl(fd, 0x5401, 0, &mut mem), Some(-25));
        let args = [fd, 0x2000, 4, 0, 0, 0];
        assert_eq!(
            fds.transfer(3, args, &mut mem, &clock).unwrap().ok(),
            Some(4)
        );
        assert_eq!(mem.r8(0x2000), 0xb1);
        assert_eq!(mem.r8(0x2001), 0xd8 ^ 151);
    }
}

#[test]
fn pipe_failure_is_atomic_and_duplicate_keeps_the_writer_alive() {
    let (mut fds, mut mem) = fixture();
    assert_eq!(fds.call(359, [0xfffc, 0, 0, 0, 0, 0], &mut mem), Err(-14));
    assert_eq!(
        fds.call(359, [0x1000, CLOEXEC | NONBLOCK, 0, 0, 0, 0], &mut mem),
        Ok(0)
    );
    assert_eq!((mem.r32(0x1000), mem.r32(0x1004)), (3, 4));
    assert_eq!(fds.call(221, [3, 1, 0, 0, 0, 0], &mut mem), Ok(1));
    assert_eq!(fds.call(41, [4, 0, 0, 0, 0, 0], &mut mem), Ok(5));
    assert_eq!(fds.call(6, [4, 0, 0, 0, 0, 0], &mut mem), Ok(0));
    let read = [3, 0x2000, 4, 0, 0, 0];
    assert_eq!(fds.call(3, read, &mut mem), Err(-11));
    assert_eq!(fds.call(4, [5, 0x1000, 4, 0, 0, 0], &mut mem), Ok(4));
    assert_eq!(fds.call(3, read, &mut mem), Ok(4));
    assert_eq!(mem.r32(0x2000), 3);
    assert_eq!(fds.call(6, [5, 0, 0, 0, 0, 0], &mut mem), Ok(0));
    assert_eq!(fds.call(3, read, &mut mem), Ok(0));
    assert_eq!(mem.fault, None);
}

#[test]
fn poll_and_select_keep_the_original_deadline_and_report_pipe_activity() {
    let (mut fds, mut mem) = fixture();
    fds.call(42, [0x1000, 0, 0, 0, 0, 0], &mut mem).unwrap();
    mem.w32(0x2000, 1 << 3);
    mem.w32(0x2104, 5000);
    let select = [4, 0x2000, 0, 0, 0x2100, 0];
    let mut deadline = None;
    assert!(fds.poll(142, select, &mut mem, 0, &mut deadline).is_err());
    assert!(
        fds.poll(142, select, &mut mem, 1_000_000, &mut deadline)
            .is_err()
    );
    assert_eq!(deadline, Some(5_000_000));
    assert_eq!(mem.r32(0x2000), 1 << 3);
    assert_eq!(
        fds.poll(142, select, &mut mem, 5_000_000, &mut deadline)
            .ok(),
        Some(0)
    );
    assert_eq!(mem.r32(0x2000), 0);
    mem.w32(0x3000, 3);
    mem.w16(0x3004, 1);
    mem.w32(0x3008, 2000);
    fds.call(4, [4, 0x3000, 4, 0, 0, 0], &mut mem).unwrap();
    assert_eq!(
        fds.poll(168, [0x3000, 2, 0, 0, 0, 0], &mut mem, 0, &mut None)
            .ok(),
        Some(2)
    );
    assert_eq!((mem.r16(0x3006), mem.r16(0x300e)), (1, 0x20));
}

#[test]
fn nvram_paths_are_guest_only_and_positioned_io_preserves_offset() {
    let (mut fds, mut mem) = fixture();
    mem.write(0x1000, b"/tmp/../../outside\0");
    assert_eq!(
        fds.path_call(5, [0x1000, 0x42, 0, 0, 0, 0], &mut mem),
        Err(-30)
    );
    let fd = open(&mut fds, &mut mem, "/data/./settings", 0x42);
    mem.write(0x2000, b"test");
    assert_eq!(fds.call(181, [fd, 0x2000, 4, 0, 4, 0], &mut mem), Ok(4));
    assert_eq!(fds.call(3, [fd, 0x3000, 8, 0, 0, 0], &mut mem), Ok(8));
    assert_eq!(mem.r32(0x3000), 0);
    assert_eq!(mem.r32(0x3004), u32::from_le_bytes(*b"test"));
    assert_eq!(
        fds.path_call(197, [fd, 0x4000, 0, 0, 0, 0], &mut mem),
        Ok(0)
    );
    assert_eq!(mem.r32(0x4030), 8);
    assert_eq!(
        fds.call(181, [fd, 0x2000, 4, 0, u32::MAX, 0], &mut mem),
        Err(-27)
    );
    assert_eq!(fds.path_call(10, [0x1000, 0, 0, 0, 0, 0], &mut mem), Ok(0));
    assert_eq!(
        fds.path_call(33, [0x1000, 0, 0, 0, 0, 0], &mut mem),
        Err(-2)
    );
    assert_eq!(fds.call(180, [fd, 0x3000, 4, 0, 4, 0], &mut mem), Ok(4));
}

#[test]
fn i2c_eeprom_wraps_and_potentiometers_scale_stereo_independently() {
    let (mut fds, mut mem) = fixture();
    let fd = open(&mut fds, &mut mem, "/dev/i2c-0", 2);
    let buf = 0x2000;
    assert_eq!(fds.ioctl(fd, 0x703, 0x50, &mut mem), Some(0));
    mem.write(buf, &[0xff, 0xff, 7, 9]);
    fds.call(4, [fd, buf, 4, 0, 0, 0], &mut mem).unwrap();
    fds.call(4, [fd, buf, 2, 0, 0, 0], &mut mem).unwrap();
    fds.call(3, [fd, buf, 2, 0, 0, 0], &mut mem).unwrap();
    assert_eq!(mem.r16(buf), 0x0907);
    fds.ioctl(fd, 0x703, 0x28, &mut mem);
    mem.write(buf, &[0, 128, 0x10, 32]);
    fds.call(4, [fd, buf, 4, 0, 0, 0], &mut mem).unwrap();
    let audio = open(&mut fds, &mut mem, "/dev/i2s", 1);
    mem.w16(buf, 1234);
    mem.w16(buf + 2, (-4000i16) as u16);
    assert_eq!(
        fds.transfer(4, [audio, buf, 4, 0, 0, 0], &mut mem, &Clock::new())
            .unwrap()
            .ok(),
        Some(4)
    );
    assert_eq!(fds.audio.drain().next(), Some([1234, -1000]));
}

#[test]
fn display_combines_four_msb_first_planes_and_enforces_frame_period() {
    let (mut fds, mut mem) = fixture();
    let fd = open(&mut fds, &mut mem, "/dev/spi0", 1);
    let args = [fd, 0x2000, 2048, 0, 0, 0];
    mem.w8(0x2000, 0x80);
    mem.w8(0x2200, 0x40);
    mem.w8(0x2400, 0x20);
    mem.w8(0x2600, 0x81);
    let mut clock = Clock::new();
    assert_eq!(
        fds.transfer(4, args, &mut mem, &clock).unwrap().ok(),
        Some(2048)
    );
    clock.cycles = 1;
    assert_eq!(&fds.display.pixels[..8], &[9, 2, 4, 0, 0, 0, 0, 8]);
    assert!(matches!(
        fds.transfer(4, args, &mut mem, &clock),
        Some(Err(Wait(15_750_000)))
    ));
    assert_eq!(fds.display.frames, 1);
}

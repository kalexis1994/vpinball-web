//! The Sega/Data East sound board: a 6809 driving a BSMT2000.
//!
//! The generation before the Whitestar AT91 sound board. A
//! 68B09E at 2 MHz runs the game's own sound program (`u7`), takes command
//! bytes from the CPU board through a latch, and answers them by programming
//! the BSMT2000's voices out of two or four megabytes of sample ROM. South Park and
//! every Sega Whitestar up to early Stern carried this board
//! (`SNDBRD_DE2S`, `se.c:357`); the port follows PinMAME's `desound.c`.
//!
//! # The memory map (`de2s_readmem`/`de2s_writemem`, `desound.c:246`)
//!
//! | range           | read              | write                      |
//! |-----------------|-------------------|----------------------------|
//! | `0000-1FFF`     | RAM               | RAM                        |
//! | `2002-2003`     | the command latch |                            |
//! | `2006-2007`     | `0x80`, "ready"   |                            |
//! | `2000-2001`     |                   | chip reset on bit 7 falling |
//! | `6000`          |                   | high byte of the next data |
//! | `A000-A0FF`     |                   | register `!offset` ← data  |
//! | `4000-FFFF`     | program ROM       |                            |
//!
//! The register address arriving inverted is just how the board wired the
//! bus; PinMAME undoes it the same way (`~offset & 0xff`, `desound.c:361`).

use vpw_audio::CabinetPlayback;
use vpw_audio::bsmt2000::Bsmt2000;
use vpw_m6809::{Bus, Cpu};

pub const CPU_CLOCK_HZ: u32 = 2_000_000;

/// The fixed interrupt the program's main loop runs on: "489Hz as measured
/// on a real machine" (`desound.c:267`).
const FIRQ_HZ: u32 = 489;

/// The board: processor, program, chip, and the two latches between worlds.
pub struct De2s {
    cpu: Cpu,
    bus: De2sBus,
    /// Cycles of the board's own 2 MHz clock.
    cycle: u64,
    next_firq: u64,
    /// Samples produced, for a host that wants to know whether it is working.
    pub produced: u64,
    /// Resampling state for [`De2s::take_audio_at`].
    phase: f64,
    previous: f32,
    playback: CabinetPlayback,
}

struct De2sBus {
    ram: [u8; 0x2000],
    /// The program, mapped at its natural home: `rom[n]` answers address `n`,
    /// and only `4000-FFFF` is decoded.
    rom: Vec<u8>,
    chip: Bsmt2000,
    /// The byte the CPU board last wrote, and the flag the 6809 polls it by.
    latch: u8,
    /// High byte for the next BSMT register write (`de2s_bsmtcmdHi_w`).
    data_hi: u8,
    /// Last value written to the reset port, for its falling edge.
    last_reset: u8,
    /// Stereo samples the chip has rendered, waiting to be taken.
    pending: Vec<(i32, i32)>,
    /// How far sample production has kept up with the CPU, in cycles.
    rendered_to: u64,
}

impl Bus for De2sBus {
    fn read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1fff => self.ram[usize::from(addr)],
            0x2002 | 0x2003 => self.latch,
            // "BSMT is always ready" (`de2s_bsmtready_r`).
            0x2006 | 0x2007 => 0x80,
            0x4000..=0xffff => self.rom[usize::from(addr)],
            _ => 0xff,
        }
    }

    fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x1fff => self.ram[usize::from(addr)] = value,
            0x2000 | 0x2001 => {
                // Firmware selects the mode while holding reset high.
                // The chip samples the register latch on release (desound.c).
                if self.last_reset & 0x80 != 0 && value & 0x80 == 0 {
                    self.chip.reset();
                }
                self.last_reset = value;
            }
            0x6000 => self.data_hi = value,
            0xa000..=0xa0ff => {
                let reg = !(addr as u8);
                self.chip
                    .write(reg, u16::from(self.data_hi) << 8 | u16::from(value));
            }
            _ => {}
        }
    }
}

impl De2s {
    /// Builds the board from the program ROM and the populated sample sockets.
    ///
    /// `u7` is 64 KB with the vectors at its top; the samples go into the
    /// region in board order — u17, u21, u36, u37 at megabyte strides
    /// (`DE2S_SOUNDROM18888`, `desound.h`) — and the chip's bank remapping
    /// takes it from there.
    pub fn new(u7: &[u8], samples: [&[u8]; 4]) -> Self {
        let mut rom = vec![0xffu8; 0x10000];
        let n = u7.len().min(0x10000);
        // A short image still ends at the top, where the vectors live.
        rom[0x10000 - n..].copy_from_slice(&u7[u7.len() - n..]);

        let region = sample_region(samples);

        let mut board = Self {
            cpu: Cpu::new(),
            bus: De2sBus {
                ram: [0; 0x2000],
                rom,
                chip: Bsmt2000::new(region, 11),
                latch: 0,
                data_hi: 0,
                last_reset: 0,
                pending: Vec::new(),
                rendered_to: 0,
            },
            cycle: 0,
            next_firq: u64::from(CPU_CLOCK_HZ / FIRQ_HZ),
            produced: 0,
            phase: 0.0,
            previous: 0.0,
            playback: CabinetPlayback::default(),
        };
        board.cpu.reset(&mut board.bus);
        board
    }

    /// Restart both the sound CPU and the sample timeline on machine reset.
    pub fn reset(&mut self) {
        self.bus.chip.reset();
        self.bus.ram.fill(0);
        self.bus.latch = 0;
        self.bus.data_hi = 0;
        self.bus.last_reset = 0;
        self.bus.pending.clear();
        self.bus.rendered_to = 0;
        self.cpu = Cpu::new();
        self.cpu.reset(&mut self.bus);
        self.cycle = 0;
        self.next_firq = u64::from(CPU_CLOCK_HZ / FIRQ_HZ);
        self.produced = 0;
        self.phase = 0.0;
        self.previous = 0.0;
        self.playback.reset();
    }

    /// A sound command from the CPU board (`soundlatch_w`). The program
    /// polls the latch from its interrupt; no line is pulled.
    pub fn send(&mut self, command: u8) {
        self.bus.latch = command;
    }

    /// Runs the board up to the game's cycle count, rendering the chip's
    /// output along the way so register writes land between the right
    /// samples.
    pub fn catch_up(&mut self, game_cycle: u64) {
        // A bound, so a host that went quiet does not owe minutes of 6809.
        let most = u64::from(CPU_CLOCK_HZ) / 10;
        let target = game_cycle.min(self.cycle + most);
        if self.cycle < target && self.bus.rendered_to < self.cycle {
            // Whatever ran before this call has already earned its samples.
            self.render_to(self.cycle);
        }
        while self.cycle < target {
            if self.cycle >= self.next_firq {
                // HOLD_LINE stays asserted until the CPU accepts the FIRQ.
                self.cpu.set_firq(true);
                self.next_firq += u64::from(CPU_CLOCK_HZ / FIRQ_HZ);
            }
            let can_acknowledge = !self.cpu.cc.f;
            let n = self.cpu.step(&mut self.bus);
            if can_acknowledge {
                self.cpu.set_firq(false);
            }
            self.cycle += u64::from(n);
        }
        self.render_to(self.cycle);
    }

    /// Brings the chip's output up to a moment on the board's clock.
    fn render_to(&mut self, cycle: u64) {
        let rate = self.bus.chip.sample_rate();
        let due = (cycle as f64 / f64::from(CPU_CLOCK_HZ) * rate) as u64;
        let done = (self.bus.rendered_to as f64 / f64::from(CPU_CLOCK_HZ) * rate) as u64;
        let owed = due.saturating_sub(done) as usize;
        if owed > 0 {
            let start = self.bus.pending.len();
            self.bus.pending.resize(start + owed, (0, 0));
            self.bus.chip.render_wide(&mut self.bus.pending[start..]);
        }
        self.bus.rendered_to = cycle;
    }

    /// Configure the cabinet amplifier without changing the ROM's commands.
    pub fn set_playback_gain(&mut self, gain: f32) {
        self.playback.set_gain(gain);
    }

    /// The raw hardware stream, with PinMAME's signed 16-bit saturation.
    pub fn take_audio(&mut self) -> Vec<(i16, i16)> {
        self.produced += self.bus.pending.len() as u64;
        self.bus.pending.drain(..).map(Bsmt2000::pcm16).collect()
    }

    pub fn pending_audio_at(&self, rate: u32) -> usize {
        let remaining = self.bus.pending.len() as f64 - self.phase;
        (remaining * f64::from(rate) / self.bus.chip.sample_rate()).ceil() as usize
    }

    /// Fold down and apply cabinet gain before any 16-bit clipping.
    pub fn take_audio_at(&mut self, rate: u32) -> Vec<f32> {
        let from = self.bus.chip.sample_rate();
        if from <= 0.0 || self.bus.pending.is_empty() || rate == 0 {
            return Vec::new();
        }
        let step = from / f64::from(rate);
        let mut out = Vec::with_capacity(self.pending_audio_at(rate) + 1);
        self.produced += self.bus.pending.len() as u64;
        self.playback.set_rate(from);
        for frame in self.bus.pending.drain(..) {
            let sample = self.playback.process_stereo_pcm(frame);
            while self.phase < 1.0 {
                let at = self.phase as f32;
                out.push(self.previous + (sample - self.previous) * at);
                self.phase += step;
            }
            self.phase -= 1.0;
            self.previous = sample;
        }
        out
    }
}

fn sample_region(samples: [&[u8]; 4]) -> Vec<u8> {
    let sockets = if samples[2].is_empty() && samples[3].is_empty() {
        2
    } else {
        4
    };
    let mut region = vec![0; sockets * 0x10_0000];
    let (sample_sockets, _) = region.as_chunks_mut::<0x10_0000>();
    for (slot, image) in sample_sockets.iter_mut().zip(samples) {
        let size = image.len().min(slot.len());
        slot[..size].copy_from_slice(&image[..size]);
        // DE2S_ROMLOAD4 and DE2S_ROMLOAD8 mirror each chip within its socket.
        if matches!(size, 0x4_0000 | 0x8_0000) {
            for copy in slot[size..].chunks_exact_mut(size) {
                copy.copy_from_slice(image);
            }
        }
    }
    region
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program whose reset vector lands on an infinite loop, which is all
    /// the plumbing tests need the 6809 to do.
    fn idle_board() -> De2s {
        let mut u7 = vec![0xffu8; 0x10000];
        // BRA * at F000: 0x20 0xFE.
        u7[0xf000] = 0x20;
        u7[0xf001] = 0xfe;
        // Reset vector at FFFE/FFFF -> F000.
        u7[0xfffe] = 0xf0;
        u7[0xffff] = 0x00;
        let empty = [0u8; 0];
        De2s::new(&u7, [&empty, &empty, &empty, &empty])
    }

    #[test]
    fn data_east_142_mirrors_both_sample_chips() {
        let mut u21 = vec![0x42; 0x40000];
        u21[0] = 0x21;
        let region = sample_region([&vec![0x17; 0x80000], &u21, &[], &[]]);
        assert_eq!(region.len(), 0x200000);
        assert_eq!(region[0xfffff], 0x17);
        for copy in region[0x100000..].as_chunks::<0x40000>().0 {
            assert_eq!(copy.as_slice(), u21.as_slice());
        }
    }

    #[test]
    fn half_megabyte_chips_repeat_without_filling_the_vacant_socket() {
        let small = vec![0x31; 0x80000];
        let mut large = vec![0x44; 0x100000];
        large[0x80000] = 0x55;
        let region = sample_region([&small, &large, &small, &[]]);
        assert_eq!(region[0xfffff], 0x31);
        assert_eq!(region[0x180000], 0x55);
        assert_eq!(region[0x2fffff], 0x31);
        assert_eq!(region[0x300000], 0);
    }

    #[test]
    fn chip_samples_the_selected_mode_when_reset_is_released() {
        let mut board = idle_board();
        let rate = board.bus.chip.sample_rate();
        board.bus.write(0x2000, 0x80);
        board.bus.write(0xa0f9, 0); // inverted register 6
        assert_eq!(board.bus.chip.sample_rate(), rate);
        board.bus.write(0x2000, 0);
        assert!(board.bus.chip.sample_rate() > 30000.0);
    }

    #[test]
    fn the_board_runs_and_makes_samples_at_the_chip_rate() {
        let mut b = idle_board();
        // A tenth of a second of board time.
        b.catch_up(u64::from(CPU_CLOCK_HZ) / 10);
        let audio = b.take_audio();
        let expect = 24000 / 10;
        assert!(
            (audio.len() as i64 - expect).abs() < 10,
            "made {} samples, wanted about {expect}",
            audio.len()
        );
    }

    #[test]
    fn cabinet_gain_survives_reset_without_changing_raw_samples() {
        let mut board = idle_board();
        board.set_playback_gain(48.);
        board.bus.pending.push((100, 100));
        assert_eq!(board.take_audio(), [(100, 100)]);
        board.bus.pending.push((45000, 45000));
        let _ = board.take_audio_at(48000);
        board.reset();
        board.bus.pending.extend([(100, 100); 2]);
        let output = board.take_audio_at(48000);
        assert_eq!(output[0], 0.);
        assert_eq!(output[3], 4800. / 32768.);
    }

    #[test]
    fn the_latch_answers_where_the_program_reads_it() {
        let mut b = idle_board();
        b.send(0x42);
        assert_eq!(b.bus.read(0x2002), 0x42);
        assert_eq!(b.bus.read(0x2006) & 0x80, 0x80, "ready must read ready");
    }

    #[test]
    fn a_register_write_reaches_the_chip_through_the_inverted_bus() {
        let mut b = idle_board();
        // Program voice 0 the way the firmware would: high byte, then the
        // low byte at the inverted register address.
        let mut reg_write = |reg: u8, val: u16| {
            b.bus.write(0x6000, (val >> 8) as u8);
            b.bus.write(0xa000 | u16::from(!reg), val as u8);
        };
        reg_write(0x37, 0); // bank 0
        reg_write(0x21, 0x4000); // loop end
        reg_write(0x16, 0x800); // rate
        // No panic and the chip took them: rendering runs the voice.
        b.catch_up(u64::from(CPU_CLOCK_HZ) / 100);
        let _ = b.take_audio();
    }
}

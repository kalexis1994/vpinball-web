//! AT91R40008 memory remapping, timers, interrupt controller and parallel I/O.
//! Shared by Whitestar's sound board and the Stern SAM main CPU.
use crate::soc::{Aic, Pio, Timer, irq};
pub const PAGE_SIZE: usize = 0x100000;

pub struct Peripherals {
    pub(crate) page0: Box<[u8]>,
    pub(crate) reset_ram: Box<[u8]>,
    pub aic: Aic,
    pub timers: [Timer; 3],
    pub pio: Pio,
    pub power: u32,
    pub remapped: bool,
    pub last_unmapped: Option<(u32, bool)>,
    pub last_read: Option<u32>,
    owed: u32,
    quiet_for: u32,
    irq_line: bool,
}

impl Default for Peripherals {
    fn default() -> Self {
        Self {
            page0: vec![0; PAGE_SIZE].into_boxed_slice(),
            reset_ram: vec![0; PAGE_SIZE].into_boxed_slice(),
            aic: Default::default(),
            timers: Default::default(),
            pio: Default::default(),
            power: 0x17c,
            remapped: false,
            last_unmapped: None,
            last_read: None,
            owed: 0,
            quiet_for: 1,
            irq_line: false,
        }
    }
}
impl Peripherals {
    pub(crate) fn cycles_to_event(&self) -> u32 {
        self.quiet_for.saturating_sub(self.owed)
    }

    /// Advances the timers and works out whether the processor should see an
    /// interrupt.
    pub fn tick(&mut self, cycles: u32) -> bool {
        // Almost every call has nothing to do. A sample interrupt at
        // twenty-four kilohertz on a forty-megahertz part is one event every
        // sixteen hundred cycles, and this is asked after every instruction,
        // so the common case has to be an add and a compare rather than three
        // timers' worth of division. The cycles are not lost, only owed.
        self.owed = self.owed.saturating_add(cycles);
        if self.owed < self.quiet_for {
            return self.irq_line;
        }
        self.settle();
        self.irq_line
    }

    /// Brings the timers up to date and works out how long they can be left
    /// alone again. Called when [`Peripherals::tick`] runs out of quiet, and before
    /// anything reads or writes a peripheral, because firmware that asks a
    /// timer for its count has to be told the truth.
    fn settle(&mut self) {
        let cycles = std::mem::take(&mut self.owed);
        for (i, timer) in self.timers.iter_mut().enumerate() {
            // Bit 4 upwards of the power register is a timer's clock.
            if self.power & (0x10 << i) != 0 {
                timer.advance(cycles);
            }
            // A peripheral's interrupt is a **line**, not an event, and the
            // controller's pending bit is that line rather than a latch of it.
            // Latching it instead is a board that interrupts once and then
            // never again: the handler reads the timer's status, which is what
            // drops the line, and a latched pending bit does not notice.
            let asserted = timer.status & timer.irq_mask != 0;
            if asserted {
                self.aic.raise(irq::TC0 + i as u32);
            } else {
                self.aic.clear(irq::TC0 + i as u32);
            }
        }
        self.irq_line = self.aic.asserted();
        self.quiet_for = self
            .timers
            .iter()
            .enumerate()
            .map(|(i, t)| match self.power & (0x10 << i) != 0 {
                true => t.until_event(),
                false => u32::MAX,
            })
            .min()
            .unwrap_or(u32::MAX)
            .max(1);
    }

    pub(crate) fn read_peripheral(&mut self, addr: u32) -> u32 {
        self.last_read = Some(addr);
        self.settle();
        match addr & 0xffff_f000 {
            // The bus interface. Only the remap register does anything.
            0xffe0_0000 => 0,
            0xfffe_0000 => {
                let channel = ((addr >> 6) & 3) as usize;
                if channel > 2 {
                    return 0;
                }
                match addr & 0x3f {
                    0x04 => self.timers[channel].mode,
                    0x10 => self.timers[channel].counter,
                    0x14 => self.timers[channel].ra,
                    0x18 => self.timers[channel].rb,
                    0x1c => self.timers[channel].rc,
                    0x20 => self.timers[channel].take_status(),
                    // The mask is read at 0x2c (`at91.c:1386`). 0x28 is the
                    // disable register, which is write-only.
                    0x2c => self.timers[channel].irq_mask,
                    _ => 0,
                }
            }
            0xffff_0000 => match addr & 0xfff {
                // The status registers, not their enable/disable pairs: which
                // lines the port controls at 0x08 and which are outputs at
                // 0x18 (`at91.c:1416,1419`). 0x00 and 0x10 are the write-only
                // enables, and the reference does not answer them.
                0x08 => self.pio.enabled,
                0x18 => self.pio.output,
                0x38 => self.pio.data,
                0x3c => self.pio.pins(),
                0x48 => self.pio.irq_mask,
                0x4c => std::mem::take(&mut self.pio.irq_status),
                _ => 0,
            },
            // Power saving: only the clock status register reads back, at
            // 0x0c (`at91.c:1465`). The other three are write-only.
            0xffff_4000 => match addr & 0xfff {
                0x0c => self.power,
                _ => 0,
            },
            // The interrupt controller. The register map is Atmel's and the
            // order of the first two blocks is the one thing in it that is
            // easy to get backwards: the **modes** are at zero and the
            // **vectors** are at 0x80, not the other way round. Swapped, the
            // controller answers a priority where the handler expects an
            // address and the processor branches into nowhere — having taken
            // the interrupt perfectly correctly.
            0xffff_f000 => match addr & 0xfff {
                0x000..=0x07f => self.aic.modes[((addr & 0x7f) / 4) as usize],
                0x080..=0x0ff => self.aic.vectors[((addr & 0x7f) / 4) as usize],
                // Reading the interrupt vector register is the acknowledge.
                0x100 => self.aic.acknowledge(),
                0x104 => self.aic.fast_vector(),
                // Which source is being serviced.
                0x108 => self.aic.in_service().unwrap_or(0),
                0x10c => self.aic.pending,
                0x110 => self.aic.enabled,
                // Whether the core's lines are asserted: bit 0 the fast one,
                // bit 1 the normal one.
                0x114 => u32::from(self.aic.asserted()) << 1,
                _ => 0,
            },
            _ => {
                self.last_unmapped = Some((addr, false));
                0
            }
        }
    }

    pub(crate) fn write_peripheral(&mut self, addr: u32, value: u32) {
        // A write can start a timer, change its divider or move its compare,
        // and all three change how long the timers may be left alone. Settling
        // first also means the cycles owed are charged against the old setup
        // rather than the new one.
        self.settle();
        match addr & 0xffff_f000 {
            0xffe0_0000 => {
                // The remap. Writing bit 0 moves the RAM the program was built
                // in down to page zero, which is the moment the board stops
                // running the BIOS and starts running the game's sound.
                if addr & 0xfff == 0x20 && value & 1 != 0 && !self.remapped {
                    self.page0.copy_from_slice(&self.reset_ram[..]);
                    self.remapped = true;
                }
            }
            0xfffe_0000 => {
                let channel = ((addr >> 6) & 3) as usize;
                if channel > 2 {
                    return;
                }
                match addr & 0x3f {
                    0x00 => {
                        // The control register: enable, disable, and the
                        // software trigger that resets the count.
                        if value & 1 != 0 {
                            self.timers[channel].running = true;
                        }
                        if value & 2 != 0 {
                            self.timers[channel].running = false;
                        }
                        if value & 4 != 0 {
                            self.timers[channel].counter = 0;
                            self.timers[channel].running = true;
                        }
                    }
                    0x04 => self.timers[channel].mode = value,
                    0x14 => self.timers[channel].ra = value,
                    0x18 => self.timers[channel].rb = value,
                    0x1c => self.timers[channel].rc = value,
                    0x24 => self.timers[channel].irq_mask |= value,
                    0x28 => self.timers[channel].irq_mask &= !value,
                    _ => {}
                }
            }
            0xffff_0000 => match addr & 0xfff {
                0x00 => self.pio.enabled |= value,
                0x04 => self.pio.enabled &= !value,
                0x10 => self.pio.output |= value,
                0x14 => self.pio.output &= !value,
                0x30 => self.pio.data |= value,
                0x34 => self.pio.data &= !value,
                0x40 => self.pio.irq_mask |= value,
                0x44 => self.pio.irq_mask &= !value,
                _ => {}
            },
            // The clock enable is at 0x04 and the disable at 0x08
            // (`at91.c:1148,1157`); 0x00 is the control register, whose only
            // job is entering idle mode, and it does not touch the clocks.
            // Decoded one register down, an enable is a disable — latent only
            // because reset already has the timer clocks on.
            0xffff_4000 => match addr & 0xfff {
                0x04 => self.power |= value,
                0x08 => self.power &= !value,
                _ => {}
            },
            0xffff_f000 => {
                let off = addr & 0xfff;
                match off {
                    0x000..=0x07f => {
                        let src = (off / 4) as usize;
                        self.aic.modes[src] = value;
                        // Bit 5 of the mode says how the source is triggered.
                        // A level-sensitive one stays pending until whatever
                        // raised it is dealt with; an edge-triggered one is
                        // cleared by being taken.
                        if value & 0x20 == 0 {
                            self.aic.level_sensitive |= 1 << src;
                        } else {
                            self.aic.level_sensitive &= !(1 << src);
                        }
                    }
                    0x080..=0x0ff => {
                        self.aic.vectors[((off - 0x80) / 4) as usize] = value;
                    }
                    0x120 => self.aic.enabled |= value,
                    0x124 => self.aic.enabled &= !value,
                    0x128 => self.aic.clear_many(value),
                    0x12c => self.aic.pending |= value,
                    0x130 => self.aic.end_of_interrupt(),
                    0x134 => self.aic.spurious_vector = value,
                    _ => {}
                }
            }
            _ => self.last_unmapped = Some((addr, true)),
        }
        // The settle above computed how long the timers may be left alone —
        // under the setup this write has just replaced. A write that starts a
        // timer, or turns its clock back on through the power register, would
        // otherwise leave a stale bound of "forever", and the sample interrupt
        // would sit unfired until the firmware happened to touch some other
        // peripheral. Settling again costs nothing — the cycles owed were
        // already taken — and recomputes the bound against what the register
        // says now.
        self.settle();
    }
}

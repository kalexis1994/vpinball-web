//! Williams WPC sound before DCS, following PinMAME's wmssnd.c.
//! Both CPUs run at 2 MHz. Command IRQ and YM2151 FIRQ are level sensitive.

mod rom;
#[cfg(test)]
mod tests;

use rom::SoundRom;
use vpw_audio::{Cvsd, Dac, DcBlocker, OutputFilter, SampleClock, Ym2151, biquad};
use vpw_m6809::{Bus, Cpu};

const YM_CLOCK_HZ: u32 = 3_579_545;
const YM_RATE: u32 = YM_CLOCK_HZ / 64;

pub struct Wpcs {
    cpu: Cpu,
    bus: SoundBus,
    remaining_cycles: i64,
    ym_clock: SampleClock,
    output_clock: SampleClock,
    output: Vec<f32>,
    pub produced: u64,
}

impl Wpcs {
    pub fn from_images(
        set: &str,
        images: &[(String, Vec<u8>)],
        rate: u32,
    ) -> Result<Option<Box<Self>>, String> {
        let Some(rom) = SoundRom::load(set, images)? else {
            return Ok(None);
        };
        let mut board = Box::new(Self {
            cpu: Cpu::new(),
            bus: SoundBus {
                rom,
                devices: Devices::new(rate),
            },
            remaining_cycles: 0,
            ym_clock: SampleClock::new(crate::CPU_CLOCK_HZ, YM_RATE),
            output_clock: SampleClock::new(crate::CPU_CLOCK_HZ, rate),
            output: Vec::new(),
            produced: 0,
        });
        board.host_reset();
        Ok(Some(board))
    }

    pub fn reset(&mut self) {
        self.bus.rom.select(0x60);
        self.bus.devices = Devices::new(self.bus.devices.rate);
        self.cpu = Cpu::new();
        self.host_reset();
        self.remaining_cycles = 0;
        self.ym_clock.reset();
        self.output_clock.reset();
        self.output.clear();
        self.produced = 0;
    }

    /// A write to the host control register only pulses CPU reset.
    pub fn host_reset(&mut self) {
        self.cpu.reset(&mut self.bus);
    }

    pub fn command(&mut self, byte: u8) {
        self.bus.devices.command = byte;
        self.bus.devices.irq = true;
    }

    pub fn status(&self) -> u8 {
        u8::from(self.bus.devices.reply_ready)
    }

    pub fn read_reply(&mut self) -> u8 {
        self.bus.devices.reply_ready = false;
        self.bus.devices.reply
    }

    pub fn advance(&mut self, cycles: u32) {
        // Carry the last instruction's overshoot across host calls.
        self.remaining_cycles += i64::from(cycles);
        while self.remaining_cycles > 0 {
            self.cpu.set_irq(self.bus.devices.irq);
            self.cpu.set_firq(self.bus.devices.ym.irq());
            let elapsed = self.cpu.step(&mut self.bus);
            self.remaining_cycles -= i64::from(elapsed);
            let devices = &mut self.bus.devices;
            for _ in 0..self.ym_clock.advance(elapsed) {
                devices.fm = devices.ym.next_sample_mono();
            }
            for _ in 0..self.output_clock.advance(elapsed) {
                self.output.push(devices.sample());
                self.produced += 1;
            }
        }
    }

    pub fn take_audio(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.output)
    }
}

struct SoundBus {
    rom: SoundRom,
    devices: Devices,
}

struct Devices {
    ram: [u8; 0x2000],
    command: u8,
    irq: bool,
    reply: u8,
    reply_ready: bool,
    ym: Ym2151,
    fm: f32,
    dac: Dac,
    speech: Cvsd,
    digit: bool,
    clock_high: bool,
    speech_filter: OutputFilter,
    dc: DcBlocker,
    volume: Option<u8>,
    rate: u32,
}

impl Devices {
    fn new(rate: u32) -> Self {
        Self {
            ram: [0; 0x2000],
            command: 0,
            irq: false,
            reply: 0,
            reply_ready: false,
            ym: Ym2151::new(YM_CLOCK_HZ, YM_RATE),
            fm: 0.0,
            dac: Dac::new(),
            speech: Cvsd::new(),
            digit: false,
            clock_high: false,
            speech_filter: OutputFilter::new(biquad::Board::Wpc89, f64::from(rate)),
            dc: DcBlocker::new(rate),
            volume: None,
            rate,
        }
    }

    fn sample(&mut self) -> f32 {
        let voice = self.speech_filter.step(self.speech.sample());
        let gain = self.volume.map_or(1.0, |level| f32::from(level) / 127.0);
        let mixed = 0.16 * self.fm + 0.70 * self.dac.sample() + voice;
        (self.dc.process(mixed) * gain).clamp(-1.0, 1.0)
    }
}

impl Bus for SoundBus {
    fn read(&mut self, address: u16) -> u8 {
        let d = &mut self.devices;
        match address {
            0..=0x1fff => d.ram[usize::from(address)],
            0x2401 => d.ym.read_status(),
            0x3000 => {
                d.irq = false;
                d.command
            }
            0x4000..=0xffff => self.rom.read(address),
            _ => 0xff,
        }
    }

    fn write(&mut self, address: u16, data: u8) {
        let d = &mut self.devices;
        match address {
            0..=0x1fff => d.ram[usize::from(address)] = data,
            0x2000 => self.rom.select(data),
            0x2400 => d.ym.write_address(data),
            0x2401 => d.ym.write_data(data),
            0x2800 => d.dac.write(data),
            0x2c00 if !d.clock_high => {
                d.speech.clock(d.digit);
                d.clock_high = true;
            }
            0x3400 => {
                d.digit = data & 1 != 0;
                d.clock_high = false;
            }
            0x3800 if data & 1 != 0 => {
                let level = d.volume.unwrap_or(0);
                d.volume = Some(if data & 2 == 0 {
                    level.saturating_add(1)
                } else {
                    level.saturating_sub(1)
                });
            }
            0x3c00 => {
                d.reply = data;
                d.reply_ready = true;
            }
            _ => {}
        }
    }
}

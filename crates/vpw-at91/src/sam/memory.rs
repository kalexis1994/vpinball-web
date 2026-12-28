//! SAM generation 1, 32 MiB U44. The fixed window and four mirrored
//! bank windows share a single flash image. Unpopulated U44 bytes read zero.
use super::io::{Outputs, Switches};
use crate::peripherals::{PAGE_SIZE, Peripherals};
use vpw_arm7::Bus;

pub(super) struct Memory {
    pub audio: super::audio::Audio,
    pub side_effect: bool,
    pub peripherals: Peripherals,
    pub outputs: Outputs,
    pub switches: Switches,
    pub zero_cross: bool,
    pub ram: Box<[u8]>,
    pub nvram: Box<[u8]>,
    flash: Vec<u8>,
    usb: [u8; 256],
}

impl Memory {
    pub fn new(image: Vec<u8>) -> Self {
        let mut peripherals = Peripherals::default();
        peripherals.page0.copy_from_slice(&image[..PAGE_SIZE]);
        peripherals.pio.input = 0xc00;
        Self {
            side_effect: true,
            audio: super::audio::Audio::default(),
            peripherals,
            outputs: Outputs::default(),
            switches: Switches::default(),
            ram: vec![0xff; PAGE_SIZE].into_boxed_slice(),
            nvram: vec![0xff; 0x20000].into_boxed_slice(),
            flash: image,
            usb: [0; 256],
            zero_cross: false,
        }
    }
    fn write_peripheral(&mut self, addr: u32, value: u32) {
        self.peripherals.write_peripheral(addr, value);
        let pio = &self.peripherals.pio;
        if matches!(addr, 0xffff_0030 | 0xffff_0034) && value & pio.enabled & pio.output != 0 {
            self.audio.pins(pio.data & pio.output);
        }
    }
    fn flash_index(&self, addr: u32) -> usize {
        let bank = if addr & 0x0080_0000 != 0 {
            self.outputs.bank
        } else {
            0
        };
        usize::from(bank) * 0x800000 + (addr as usize & 0x7fffff)
    }
    fn bytes(&self, addr: u32) -> Option<(&[u8], usize)> {
        let offset = addr as usize & 0xfffff;
        Some(match addr >> 20 {
            0 => (&self.peripherals.page0, offset),
            3 => (&self.peripherals.reset_ram, offset),
            0x10 => (&self.ram, offset),
            0x21 if offset < self.nvram.len() => (&self.nvram, offset),
            0x40..=0x7f => (&self.flash, self.flash_index(addr)),
            _ => return None,
        })
    }
}

impl Bus for Memory {
    fn read8(&mut self, addr: u32) -> u8 {
        if let Some((data, index)) = self.bytes(addr) {
            return data.get(index).copied().unwrap_or(0);
        }
        self.side_effect = true;
        match addr {
            0x0110_0000..=0x0110_0005 => self.switches.read(addr & 7),
            0x0240_0025 => 0x3b | (u8::from(self.zero_cross) << 2),
            0x0300_0000..=0x0300_00ff => self.usb[addr as usize & 255],
            0xffe0_0000..=u32::MAX => {
                (self.peripherals.read_peripheral(addr & !3) >> ((addr & 3) * 8)) as u8
            }
            _ => 0,
        }
    }
    fn read32(&mut self, addr: u32) -> u32 {
        let addr = addr & !3;
        if let Some((bytes, i)) = self.bytes(addr) {
            return bytes
                .get(i..i + 4)
                .map_or(0, |slice| u32::from_le_bytes(slice.try_into().unwrap()));
        }
        self.side_effect = true;
        if addr >= 0xffe0_0000 {
            return self.peripherals.read_peripheral(addr);
        }
        u32::from_le_bytes(std::array::from_fn(|i| self.read8(addr + i as u32)))
    }
    fn write8(&mut self, addr: u32, value: u8) {
        self.side_effect = true;
        let offset = addr as usize & 0xfffff;
        match addr {
            0..=0xfffff => self.peripherals.page0[offset] = value,
            0x0030_0000..=0x003f_ffff => self.peripherals.reset_ram[offset] = value,
            0x0109_f000..=0x010f_ffff => self
                .audio
                .write(addr & 2 != 0, u16::from(value) << (8 * (addr & 1))),
            0x0100_0000..=0x0109_efff => self.ram[offset] = value,
            0x0110_0008 => {
                self.switches.strobe = if value.is_power_of_two() {
                    value.trailing_zeros() as u8
                } else {
                    0
                }
            }
            0x0210_0000..=0x0211_ffff => self.nvram[offset] = value,
            0x0300_0000..=0x0300_00ff => self.usb[offset] = value,
            0xffe0_0000..=u32::MAX => {
                self.write_peripheral(addr & !3, u32::from(value) << ((addr & 3) * 8))
            }
            _ => self.outputs.write(addr, value),
        }
    }
    fn write16(&mut self, addr: u32, value: u16) {
        if (0x0109_f000..=0x010f_ffff).contains(&addr) {
            self.side_effect = true;
            self.audio.write(addr & 2 != 0, value);
        } else {
            self.write8(addr, value as u8);
            self.write8(addr.wrapping_add(1), (value >> 8) as u8);
        }
    }
    fn write32(&mut self, addr: u32, value: u32) {
        self.side_effect = true;
        let addr = addr & !3;
        if addr >= 0xffe0_0000 {
            self.write_peripheral(addr, value);
            return;
        }
        if (0x0109_f000..=0x010f_ffff).contains(&addr) {
            // samxilinx_w prioritizes the upper lane on a full-word store.
            self.audio.write(true, (value >> 16) as u16);
            return;
        }
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.write8(addr + i as u32, b);
        }
    }
}

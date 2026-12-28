//! SAM U19/U20 latches and switch multiplexers (PinMAME sam.c).
#[derive(Default)]
pub struct Outputs {
    pub lamps: [u8; 10],
    lamp_scan: [u8; 10],
    pub coils: u32,
    pub gi: bool,
    pub lamp_strobe: u16,
    pub lamp_rows: u8,
    pub video_pages: [u8; 2],
    pub bank: u8,
}

impl Outputs {
    pub(super) fn finish_lamp_scan(&mut self) {
        self.lamps = std::mem::take(&mut self.lamp_scan);
    }

    pub fn lamp(&self, number: u8) -> bool {
        if !(1..=80).contains(&number) {
            return false;
        }
        let n = number - 1;
        self.lamps[usize::from(n / 8)] & (1 << (n % 8)) != 0
    }

    pub(super) fn write(&mut self, addr: u32, value: u8) {
        match addr {
            0x0110_0020 => self.video_pages[0] = value,
            0x0110_0022 => self.video_pages[1] = value,
            0x0258_0000 => self.bank = value & 3,
            0x0240_0020..=0x0240_0023 => {
                let shift = [8, 0, 16, 24][(addr & 3) as usize];
                self.coils = (self.coils & !(255 << shift)) | (u32::from(value) << shift);
            }
            0x0240_0028 => self.lamp_strobe = (self.lamp_strobe & 0x300) | u16::from(value),
            0x0240_0029 => {
                self.lamp_strobe = (self.lamp_strobe & 255) | (u16::from(value & 3) << 8)
            }
            0x0240_002a => self.lamp_rows = value.reverse_bits(),
            0x0240_002b => self.gi = value & 1 == 0,
            _ => return,
        }
        if (0x0240_0028..=0x0240_002a).contains(&addr) && self.lamp_rows != 0 {
            for (col, latch) in self.lamp_scan.iter_mut().enumerate() {
                if self.lamp_strobe & (1 << col) != 0 {
                    *latch |= self.lamp_rows;
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Switches {
    columns: [u8; 12],
    pub(super) strobe: u8,
}

impl Switches {
    fn location(number: i32) -> Option<(usize, u8)> {
        if !(-7..=88).contains(&number) {
            return None;
        }
        let index = (number + 7) as usize;
        Some((index / 8, 1 << (index % 8)))
    }
    pub fn set(&mut self, number: i32, on: bool) -> bool {
        let Some((col, mask)) = Self::location(number) else {
            return false;
        };
        self.columns[col] = (self.columns[col] & !mask) | if on { mask } else { 0 };
        true
    }
    pub fn closed(&self, number: i32) -> bool {
        Self::location(number).is_some_and(|(col, mask)| self.columns[col] & mask != 0)
    }
    pub(super) fn read(&self, offset: u32) -> u8 {
        !match offset {
            0 | 1 if self.strobe < 4 => {
                self.columns[1 + usize::from(self.strobe) * 2 + offset as usize]
            }
            2 => self.columns[9],
            3 => {
                // Cabinet buttons in reversed nibbles. Each button drives its EOS.
                let buttons = self.columns[11].reverse_bits().rotate_left(4);
                buttons | ((buttons & 0x55) << 1)
            }
            4 => self.columns[0],
            5 => 0x80, // U.S. defaults, DIP 8 off
            _ => 0,
        }
    }
}

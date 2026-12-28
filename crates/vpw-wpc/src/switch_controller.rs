//! WPC-S/95 switch controller. Register behavior and factory identities
//! follow PinMAME wpc.c (wpc_pic_r, wpc_pic_w and wpc_serialCnv).
#[derive(Default)]
pub(crate) struct SwitchController {
    command: u8,
    count: u8,
    serial: [u8; 16],
    shift: u8,
    code: [u8; 3],
    pending: usize,
    pub(crate) mismatched: bool,
}

impl SwitchController {
    pub(crate) fn new(id: &[u8; 20]) -> Self {
        let digit = |i: usize| u32::from(id[i] - b'0');
        let mut serial = [0; 16];
        serial[10] = 0x12;
        serial[2] = 0x34;
        let first = digit(5) + 10 * digit(8) + 100 * digit(1) + 5 * u32::from(serial[10]);
        [_, serial[1], serial[11], serial[9]] = (first * 7117 + 127984).to_be_bytes();
        let second = digit(7)
            + 10 * digit(9)
            + 100 * digit(0)
            + 1000 * digit(18)
            + 10000 * digit(2)
            + 2 * u32::from(serial[10])
            + u32::from(serial[2]);
        [serial[7], serial[12], serial[0], serial[8]] = (second * 4223 + 0x71e259).to_be_bytes();
        let third =
            digit(17) + 10 * digit(6) + 100 * digit(4) + 1000 * digit(19) + u32::from(serial[2]);
        [_, serial[3], serial[14], serial[6]] = (third * 581 + 15732).to_be_bytes();
        let suffix = (11..=15).rev().fold(0, |acc, i| acc * 10 + 9 - digit(i));
        [_, _, serial[15], serial[4]] = suffix.to_be_bytes();
        let game = 100 * digit(0) + 10 * digit(1) + digit(2);
        let word = |a: usize, b: usize| u32::from(u16::from_be_bytes([id[a], id[b]]));
        let [_, a, b, c] = ((game >> 8) * word(17, 19) + (game & 255) * word(18, 17)).to_be_bytes();
        Self {
            serial,
            code: [a, b, c],
            ..Self::default()
        }
    }

    pub(crate) fn reset(&mut self) {
        self.pending = 0;
        self.mismatched = false;
        self.write(0);
    }

    pub(crate) fn write(&mut self, data: u8) {
        if self.pending != 0 {
            self.mismatched |= self.code[3 - self.pending] != data;
            self.pending -= 1;
        } else {
            match data {
                0 => {
                    self.shift = 0xa5;
                    self.serial[5] = self.serial[0] ^ self.serial[15];
                    self.serial[13] = self.serial[2] ^ self.serial[12];
                    self.count = 0x20;
                }
                0x20 => {
                    self.pending = 3;
                    self.mismatched = false;
                }
                0x0d => self.count = self.count.wrapping_sub(1) & 31,
                _ => {}
            }
        }
        self.command = data;
    }

    pub(crate) fn read(&mut self, switches: &[u8; 8], inverted: &[u8; 8]) -> u8 {
        match self.command {
            0x0d => self.count,
            0x16..=0x1d => {
                let column = usize::from(self.command - 0x16);
                switches[column] ^ inverted[column]
            }
            0x70..=0x7f => {
                let value = self.serial[usize::from(self.command & 15)];
                self.shift = (self.shift >> 4) | (self.command << 4);
                self.serial[5] = (self.serial[5] ^ self.shift).wrapping_add(self.serial[13]);
                self.serial[13] = self.serial[13].wrapping_add(self.shift) ^ self.serial[5];
                value
            }
            _ => 0,
        }
    }
}

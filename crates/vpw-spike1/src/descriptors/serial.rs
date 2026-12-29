//! Linux ARM tty setup for the node bus. Payloads require a board response.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
const STANDARD: [u32; 16] = [
    0, 50, 75, 110, 134, 150, 200, 300, 600, 1200, 1800, 2400, 4800, 9600, 19200, 38400,
];
const EXTENDED: [u32; 16] = [
    0, 57600, 115200, 230400, 460800, 500000, 576000, 921600, 1000000, 1152000, 1500000, 2000000,
    2500000, 3000000, 3500000, 4000000,
];

pub(crate) struct Serial {
    flags: u32,
    pub character_ns: u64,
}
impl Serial {
    pub fn new() -> Self {
        let mut line = Self {
            flags: 0,
            character_ns: 0,
        };
        line.configure(0xcbd);
        line
    }
    fn configure(&mut self, flags: u32) {
        let rates = if flags & 0x1000 != 0 {
            EXTENDED
        } else {
            STANDARD
        };
        let baud = u64::from(rates[(flags & 15) as usize]);
        if let Some(baud) = std::num::NonZeroU64::new(baud) {
            self.flags = flags;
            let bits = 1
                + 5
                + ((flags >> 4) & 3)
                + u32::from(flags & 0x100 != 0)
                + 1
                + u32::from(flags & 0x40 != 0);
            self.character_ns = (u64::from(bits) * 1_000_000_000 + baud.get() / 2) / baud;
        }
    }
    pub fn ioctl(&mut self, request: u32, arg: u32, mem: &mut AddressSpace) -> Option<i32> {
        Some(match request {
            0x5401 => {
                let mut termios = [0; 36];
                termios[8..12].copy_from_slice(&self.flags.to_le_bytes());
                mem.copy_out(arg, &termios).unwrap_or_else(|e| e)
            }
            0x5402..=0x5404 => {
                if !mem.accessible(arg, 12) {
                    return Some(-14);
                }
                self.configure(mem.r32(arg + 8));
                0
            }
            // Before the first transfer the transmit and receive queues are empty.
            0x5409..=0x540b | 0x541e | 0x541f => 0,
            _ => return None,
        })
    }
}

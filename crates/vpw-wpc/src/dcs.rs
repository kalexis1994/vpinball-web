//! Williams DCS (WPC-S) and DCS-95. Board wiring follows PinMAME
//! src/wpc/wmssnd.c. Firmware and PCM stay local to the loaded machine.
mod arithmetic;
mod instructions;
mod registers;
mod sport;
#[cfg(test)]
mod tests;
use registers::Cpu;
pub use sport::AudioStats;
use sport::Transmitter;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Original,
    Wpc95,
}

pub struct Dcs {
    layout: Layout,
    sockets: Vec<Vec<u8>>,
    program: Box<[u32]>,
    data: Box<[u16]>,
    bank_low: u16,
    bank_high: u16,
    ram_bank: u16,
    cpu: Cpu,
    control: [u16; 32],
    command: u8,
    command_ready: bool,
    reply: u8,
    reply_ready: bool,
    transmitter: Transmitter,
    playback: Option<vpw_audio::CabinetPlayback>,
}
impl Dcs {
    /// A CPU-only ZIP retains the silent WPC boot path. Once the sound
    /// program is present, require all the sockets for this revision.
    pub fn from_images(
        set: &str,
        mut images: Vec<(String, Vec<u8>)>,
    ) -> Result<Option<Box<Self>>, String> {
        let (layout, names, small): (_, &[&str], usize) = match set {
            "afm_113b" => (Layout::Wpc95, &["afm_s2.l1", "afm_s3.l1", "afm_s4.l1"], 0),
            "mm_109b" => (
                Layout::Wpc95,
                &[
                    "mm_s2.1_0",
                    "mm_sav3.rom",
                    "mm_sav4.rom",
                    "mm_sav5.rom",
                    "mm_sav6.rom",
                ],
                1,
            ),
            "tom_13" | "tom_14hb" => (
                Layout::Original,
                &[
                    "tm_u2_s.l2",
                    "tm_u3_s.l2",
                    "tm_u4_s.l2",
                    "tm_u5_s.l2",
                    "tm_u6_s.l2",
                    "tm_u7_s.l2",
                ],
                6,
            ),
            _ => return Ok(None),
        };
        if !images
            .iter()
            .any(|(name, _)| names.contains(&name.as_str()))
        {
            return Ok(None);
        }
        let mut sockets = Vec::new();
        for (slot, &chip) in names.iter().enumerate() {
            let index = images
                .iter()
                .position(|(name, _)| name == chip)
                .ok_or_else(|| format!("missing DCS image {chip}"))?;
            let (_, image) = images.swap_remove(index);
            if image.len() != if slot < small { 0x80000 } else { 0x100000 } {
                return Err(format!("invalid size for DCS image {chip}"));
            }
            sockets.push(image);
        }
        let mut board = Box::new(Self {
            layout,
            sockets,
            program: vec![0; 0x4000].into_boxed_slice(),
            data: vec![0; 0x5000].into_boxed_slice(),
            bank_low: 0,
            bank_high: 0,
            ram_bank: 0,
            cpu: Cpu::default(),
            control: [0; 32],
            command: 0,
            command_ready: false,
            reply: 0,
            reply_ready: false,
            transmitter: Transmitter::default(),
            playback: None,
        });
        board.boot(0);
        Ok(Some(board))
    }
    // Each ROM socket occupies 1 MiB. The 512 KiB parts mirror A19.
    fn rom(&self, offset: usize) -> u8 {
        self.sockets
            .get(offset >> 20)
            .map_or(0, |chip| chip[offset & (chip.len() - 1)])
    }
    fn boot(&mut self, page: usize) {
        self.cpu.reset_execution();
        self.transmitter.stop();
        let start = page << 12;
        let words = 8 * (usize::from(self.rom(start + 3)) + 1);
        for i in 0..words {
            let address = start + i * 4;
            self.program[i] = u32::from_be_bytes([
                0,
                self.rom(address),
                self.rom(address + 1),
                self.rom(address + 2),
            ]);
        }
    }
    pub fn reset(&mut self) {
        self.transmitter = Transmitter::default();
        if let Some(playback) = &mut self.playback {
            playback.reset();
        }
        self.cpu = Cpu::default();
        self.command_ready = false;
        self.reply_ready = false;
        self.control.fill(0);
        self.bank_low = 0;
        self.bank_high = 0;
        self.ram_bank = 0;
        self.boot(0);
    }
    /// A host reset restarts the DSP. Keep the DAC timeline and the
    /// session counters continuous across resets during a game.
    pub fn host_reset(&mut self) {
        self.transmitter.stats.resets += 1;
        // The WPC reset line pulses the processor, leaving the external
        // ROM/RAM selectors and the host's pending reply intact.
        self.command_ready = false;
        self.boot(0);
    }
    pub fn command(&mut self, byte: u8) {
        self.transmitter.stats.commands += 1;
        self.transmitter.stats.overruns += u64::from(self.command_ready);
        self.command = byte;
        self.command_ready = true;
        self.cpu.pending |= 32;
    }
    pub fn status(&self) -> u8 {
        u8::from(self.reply_ready) << 7
    }
    pub fn read_reply(&mut self) -> u8 {
        self.reply_ready = false;
        self.reply
    }
    fn read_command(&mut self) -> u16 {
        self.command_ready = false;
        self.cpu.pending &= !32;
        u16::from(self.command)
    }
    fn send_reply(&mut self, value: u16) {
        self.transmitter.stats.replies += 1;
        self.reply = value as u8;
        self.reply_ready = true;
    }
    fn read_program(&mut self, address: usize) -> u16 {
        if self.layout == Layout::Original && address == 0x3000 {
            self.cpu.extension = 0;
            return self.read_command();
        }
        let word = self.program[address];
        self.cpu.extension = word as u8;
        (word >> 8) as u16
    }
    fn store_program(&mut self, address: usize, value: u16) {
        if self.layout == Layout::Original && address == 0x3000 {
            self.send_reply(value);
            return;
        }
        self.program[address] = (u32::from(value) << 8) | u32::from(self.cpu.extension);
    }
    fn ram_address(&self, addr: usize) -> usize {
        if self.layout == Layout::Wpc95
            && (0x2000..0x3000).contains(&addr)
            && self.ram_bank & 8 != 0
        {
            addr + 0x2000
        } else {
            addr
        }
    }
    fn read_data(&mut self, addr: usize) -> u16 {
        match (self.layout, addr) {
            (Layout::Original, 0x2000..=0x2fff) => {
                u16::from(self.rom(((self.bank_low as usize & 2047) << 12) | (addr & 4095)))
            }
            (Layout::Wpc95, 0..=0x7ff) => {
                let high = self.bank_high as usize;
                let offset = ((high & 28) << 18)
                    | ((high & 1) << 19)
                    | ((self.bank_low as usize & 255) << 11);
                u16::from(self.rom(offset | addr))
            }
            (Layout::Wpc95, 0x3200) => self.ram_bank,
            (Layout::Wpc95, 0x3300) => self.read_command(),
            (_, 0x3fe0..=0x3fff) => self.control[addr & 31],
            _ => self.data[self.ram_address(addr)],
        }
    }
    fn store_data(&mut self, addr: usize, value: u16) {
        match (self.layout, addr) {
            (_, 0x3000) => self.bank_low = value,
            (Layout::Wpc95, 0x3100) => self.bank_high = value,
            (Layout::Wpc95, 0x3200) => self.ram_bank = value,
            (Layout::Wpc95, 0x3300) => self.send_reply(value),
            (_, 0x3fe0..=0x3fff) => {
                self.control[addr & 31] = value;
                if addr == 0x3fff && value & 0x200 != 0 {
                    self.control[31] &= !0x200;
                    self.boot(self.bank_low as usize & 255);
                }
                if self.control[31] & 0x800 == 0 || self.control[15] & 2 == 0 {
                    self.transmitter.stop();
                }
            }
            _ => {
                let index = self.ram_address(addr);
                self.data[index] = value;
            }
        }
    }
}

//! Per-process ARM file descriptions. No guest path is opened on the host.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

mod audio;
mod display;
mod i2c;
mod line_sense;
mod paths;
mod poll;
mod serial;
mod spi;
pub(crate) struct Wait(pub u64);
mod storage;
#[cfg(test)]
mod tests;
mod vectored;
const LIMIT: usize = 1024;
const NONBLOCK: u32 = 0x800;
const CLOEXEC: u32 = 0x80000;
const CAPACITY: u32 = 65536;

type Pipe = Rc<RefCell<VecDeque<u8>>>;
enum File {
    Directory(Vec<(String, u8)>),
    Node(paths::Node),
    Console,
    Reader(Pipe),
    Writer(Pipe),
}
struct OpenFile {
    slave: Cell<u16>,
    position: Cell<u64>,
    flags: Cell<u32>,
    file: File,
}
#[derive(Clone)]
struct Descriptor {
    open: Rc<OpenFile>,
    cloexec: bool,
}
impl Descriptor {
    fn new(file: File, flags: u32) -> Self {
        Self {
            open: Rc::new(OpenFile {
                slave: Cell::new(0),
                position: Cell::new(0),
                flags: Cell::new(flags & !CLOEXEC),
                file,
            }),
            cloexec: flags & CLOEXEC != 0,
        }
    }
}

pub(crate) struct Descriptors {
    pub nodes: crate::node_bus::NodeBus,
    pub audio: audio::Audio,
    pub serial: serial::Serial,
    adc: line_sense::LineSense,
    pub display: display::Display,
    pub inputs: spi::Inputs,
    bus: i2c::Bus,
    pub paths: paths::Paths,
    slots: Vec<Option<Descriptor>>,
}
impl Descriptors {
    pub fn transfer(
        &mut self,
        nr: u32,
        args: [u32; 6],
        mem: &mut AddressSpace,
        clock: &crate::clock::Clock,
    ) -> Option<Result<u32, Wait>> {
        let now = clock.now();
        let [fd, buf, len, ..] = args;
        Some(match (self.device(fd), nr) {
            (Some("/dev/random" | "/dev/urandom"), 3) => {
                if !mem.accessible(buf, len) {
                    return Some(Ok((-14i32) as u32));
                }
                // PinMAME seeds the game's simulated device from the virtual clock.
                let seed = clock.cycles.wrapping_mul(2_654_435_761);
                for i in 0..len {
                    let byte = (seed >> (i % 24)) as u8 ^ (i as u8).wrapping_mul(151);
                    mem.w8(buf + i, byte);
                }
                Ok(len)
            }
            (Some("/dev/ttyS3" | "/dev/ttyS4"), 4) => {
                if len > 258 {
                    return Some(Ok((-90i32) as u32));
                }
                if !mem.accessible(buf, len) {
                    return Some(Ok((-14i32) as u32));
                }
                let mut packet = [0u8; 258];
                for i in 0..len {
                    packet[i as usize] = mem.r8(buf + i)
                }
                Ok(self
                    .nodes
                    .write(mem, &packet[..len as usize], now, self.serial.character_ns)
                    as u32)
            }
            (Some("/dev/ttyS3" | "/dev/ttyS4"), 3) => {
                if len != 0
                    && let Some(at) = self.nodes.arrival()
                    && at > now
                {
                    Err(Wait(at))
                } else {
                    Ok(self.nodes.read(now, mem, buf, len) as u32)
                }
            }
            (Some("/dev/i2s"), 4) => self.audio.write(mem, buf, len, now, self.bus.volume()),
            (Some("/dev/adc"), 3) => self.adc.read(mem, buf, len, now),
            (Some("/dev/spi0"), 4) if len == 2048 => {
                if now < self.display.next_ns {
                    Err(Wait(self.display.next_ns))
                } else {
                    Ok(self
                        .display
                        .write(mem, buf, now)
                        .unwrap_or_else(|e| e as u32))
                }
            }
            (None | Some("/dev/i2c-0"), _) => match self.call(nr, args, mem) {
                Err(-11) if self.slots[fd as usize].as_ref()?.open.flags.get() & NONBLOCK == 0 => {
                    Err(Wait(now + poll::RECHECK_NS))
                }
                result => Ok(result.unwrap_or_else(|e| e) as u32),
            },
            _ => return None,
        })
    }
    pub fn device(&self, fd: u32) -> Option<&str> {
        match &self.slots.get(fd as usize)?.as_ref()?.open.file {
            File::Node(paths::Node::Device(path)) => Some(path),
            _ => None,
        }
    }
    pub fn ioctl(
        &mut self,
        fd: u32,
        request: u32,
        arg: u32,
        mem: &mut AddressSpace,
    ) -> Option<i32> {
        let Some(descriptor) = self.slots.get(fd as usize).and_then(Option::as_ref) else {
            return Some(-9);
        };
        if request == 0x541b {
            let count = match &descriptor.open.file {
                File::Reader(pipe) => pipe.borrow().len() as u32,
                _ => 0,
            };
            return Some(
                mem.copy_out(arg, &count.to_le_bytes())
                    .unwrap_or_else(|e| e),
            );
        }
        Some(match (self.device(fd), request) {
            (None | Some("/dev/random" | "/dev/urandom"), _) => -25,
            (Some("/dev/i2s"), _) => return self.audio.configure(request, arg, mem),
            (Some("/dev/ttyS3" | "/dev/ttyS4"), _) => return self.serial.ioctl(request, arg, mem),
            (Some("/dev/spi1"), r) if r & 0xc000ffff == 0x40006b00 => {
                self.inputs.message(mem, r, arg).unwrap_or_else(|e| e)
            }
            (Some("/dev/i2c-0"), 0x703 | 0x706) => {
                descriptor.open.slave.set(arg as u16);
                0
            }
            (Some("/dev/i2c-0"), 0x707) => self.bus.transaction(mem, arg).unwrap_or_else(|e| e),
            (Some("/dev/i2c-0"), _) => -22,
            (Some("/dev/dmd"), 0x3d00..=0x3d02) => 0,
            (Some("/dev/adc"), 0x4202) => 3600,
            (Some("/dev/adc"), 0x4204 | 0x4206) => 0,
            (Some("/dev/amp"), 0x3f00) => 0,
            (Some("/dev/backlight"), 0x4001) => 0,
            // The reference accepts GPIO setup, with no external pins attached.
            (Some("/dev/gpio"), 0x3c00..=0x3c04) => 0,
            (Some("/dev/spi0" | "/dev/spi1"), 0x40046b04 | 0x40016b01 | 0x40016b03) => 0,
            _ => return None,
        })
    }
    pub fn new(game: crate::Game) -> Self {
        let mut slots = vec![None; LIMIT];
        for (index, slot) in slots[..3].iter_mut().enumerate() {
            *slot = Some(Descriptor::new(File::Console, u32::from(index != 0)));
        }
        Self {
            slots,
            nodes: Default::default(),
            paths: paths::Paths::new(game),
            bus: i2c::Bus::new(),
            inputs: Default::default(),
            display: display::Display::new(),
            adc: Default::default(),
            serial: serial::Serial::new(),
            audio: audio::Audio::new(),
        }
    }
    fn free(&self, start: usize) -> Result<usize, i32> {
        (start..LIMIT).find(|&i| self.slots[i].is_none()).ok_or(-24)
    }
    fn pipe(&mut self, mem: &mut AddressSpace, addr: u32, flags: u32) -> Result<i32, i32> {
        if flags & !(NONBLOCK | CLOEXEC) != 0 {
            return Err(-22);
        }
        if !mem.accessible(addr, 8) {
            return Err(-14);
        }
        let read = self.free(3)?;
        let write = self.free(read + 1)?;
        let queue = Pipe::default();
        self.slots[read] = Some(Descriptor::new(File::Reader(queue.clone()), flags));
        self.slots[write] = Some(Descriptor::new(File::Writer(queue), flags | 1));
        mem.w32(addr, read as u32);
        mem.w32(addr + 4, write as u32);
        Ok(0)
    }
    pub fn call(&mut self, nr: u32, args: [u32; 6], mem: &mut AddressSpace) -> Result<i32, i32> {
        let [fd, a, b, ..] = args;
        if matches!(nr, 42 | 359) {
            return self.pipe(mem, fd, if nr == 42 { 0 } else { a });
        }
        let slot = self.slots.get_mut(fd as usize).ok_or(-9)?;
        let descriptor = slot.as_mut().ok_or(-9)?;
        let open = &descriptor.open;
        let flags = open.flags.get();
        match nr {
            118 | 148 => Ok(0),
            19 | 140 | 180 | 181 => open.storage(nr, args, mem),
            3 | 4
                if matches!(
                    open.file,
                    File::Node(paths::Node::Firmware(..) | paths::Node::Written(_))
                ) =>
            {
                open.storage(nr, args, mem)
            }
            6 => {
                *slot = None;
                Ok(0)
            }
            41 | 63 | 55 | 221 if matches!(nr, 41 | 63) || a == 0 => {
                if nr == 63 && fd == a {
                    return Ok(fd as i32);
                }
                let copy = Descriptor {
                    open: open.clone(),
                    cloexec: false,
                };
                let target = match nr {
                    63 if a as usize >= LIMIT => return Err(-9),
                    63 => a as usize,
                    41 => self.free(0)?,
                    _ => self.free(b as usize)?,
                };
                self.slots[target] = Some(copy);
                Ok(target as i32)
            }
            55 | 221 => match a {
                1 => Ok(descriptor.cloexec as i32),
                2 => {
                    descriptor.cloexec = b & 1 != 0;
                    Ok(0)
                }
                3 => Ok(flags as i32),
                4 => {
                    open.flags.set(flags & !NONBLOCK | b & NONBLOCK);
                    Ok(0)
                }
                _ => Err(-22),
            },
            3 | 4 if b == 0 => Ok(0),
            3 | 4 if matches!(&open.file,File::Node(paths::Node::Device(path)) if path=="/dev/i2c-0") => {
                self.bus.transfer(mem, open.slave.get(), nr == 3, a, b)
            }
            3 | 4 if !mem.accessible(a, b.min(CAPACITY)) => Err(-14),
            3 => match &open.file {
                File::Console if flags & 3 == 0 => Ok(0),
                File::Reader(queue) => {
                    let mut bytes = queue.borrow_mut();
                    if bytes.is_empty() && Rc::strong_count(queue) > 1 {
                        return Err(-11);
                    }
                    let count = bytes.len().min(b as usize);
                    mem.write(a, &bytes.make_contiguous()[..count]);
                    bytes.drain(..count);
                    Ok(count as i32)
                }
                _ => Err(-9),
            },
            4 => match &open.file {
                File::Console if flags & 3 != 0 => Ok(b.min(CAPACITY) as i32),
                File::Writer(queue) => {
                    if Rc::strong_count(queue) == 1 {
                        return Err(-32);
                    }
                    let mut bytes = queue.borrow_mut();
                    let count = b.min(CAPACITY - bytes.len() as u32);
                    if count == 0 || (b <= 4096 && count < b) {
                        return Err(-11);
                    }
                    bytes.extend((0..count).map(|i| mem.r8(a + i)));
                    Ok(count as i32)
                }
                _ => Err(-9),
            },
            _ => Err(-38),
        }
    }
}

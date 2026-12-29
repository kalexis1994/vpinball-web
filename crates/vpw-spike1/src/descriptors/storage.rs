//! Seekable files and an in-memory write layer for /data and /tmp.
use super::{CAPACITY, File, OpenFile, paths::Node};
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
use std::{cell::Cell, rc::Rc};

const LIMIT: usize = 32 * 1024 * 1024;
pub(super) struct Contents {
    usage: Rc<Cell<usize>>,
    bytes: Vec<u8>,
}
impl Contents {
    pub fn new(usage: Rc<Cell<usize>>) -> Self {
        Self {
            usage,
            bytes: Vec::new(),
        }
    }
    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    pub fn truncate(&mut self) {
        self.usage.set(self.usage.get() - self.bytes.len());
        self.bytes = Vec::new();
    }
    fn write(&mut self, at: u64, len: u32, mem: &mut AddressSpace, buf: u32) -> Result<(), i32> {
        let end = at
            .checked_add(u64::from(len))
            .filter(|&end| end <= LIMIT as u64)
            .ok_or(-27)? as usize;
        let usage = self.usage.get() + end.saturating_sub(self.bytes.len());
        if usage > LIMIT {
            return Err(-28);
        }
        self.usage.set(usage);
        if end > self.bytes.len() {
            self.bytes.resize(end, 0)
        }
        for i in 0..len {
            self.bytes[at as usize + i as usize] = mem.r8(buf + i)
        }
        Ok(())
    }
}
impl Drop for Contents {
    fn drop(&mut self) {
        self.truncate()
    }
}
impl OpenFile {
    fn length(&self) -> Result<u64, i32> {
        match &self.file {
            File::Node(Node::Firmware(_, size)) => Ok(*size),
            File::Node(Node::Written(data)) => Ok(data.borrow().len()),
            _ => Err(-29),
        }
    }

    pub fn storage(
        &self,
        nr: u32,
        [_, a, b, c, d, e]: [u32; 6],
        mem: &mut AddressSpace,
    ) -> Result<i32, i32> {
        let size = self.length()?;
        if matches!(nr, 19 | 140) {
            let (offset, origin) = if nr == 19 {
                (a as i32 as i64, b)
            } else {
                (((a as u64) << 32 | b as u64) as i64, d)
            };
            let base = match origin {
                0 => 0,
                1 => self.position.get(),
                2 => size,
                _ => return Err(-22),
            };
            let result = base
                .checked_add_signed(offset)
                .filter(|&n| n <= i64::MAX as u64)
                .ok_or(-22)?;
            if nr == 140 {
                mem.copy_out(c, &result.to_le_bytes())?;
            } else if result > i32::MAX as u64 {
                return Err(-75);
            }
            self.position.set(result);
            return Ok(if nr == 140 { 0 } else { result as i32 });
        }
        let positional = matches!(nr, 180 | 181);
        let writing = matches!(nr, 4 | 181);
        let flags = self.flags.get();
        if matches!((flags & 3, writing), (0, true) | (1, false)) {
            return Err(-9);
        }
        let offset = if positional {
            (e as u64) << 32 | d as u64
        } else if writing && flags & 0x400 != 0 {
            size
        } else {
            self.position.get()
        };
        if offset > i64::MAX as u64 {
            return Err(-22);
        }
        let mut count = b.min(CAPACITY);
        if !writing {
            count = (count as u64).min(size.saturating_sub(offset)) as u32
        }
        if count == 0 {
            return Ok(0);
        }
        if !mem.accessible(a, count) {
            return Err(-14);
        }
        match &self.file {
            File::Node(Node::Written(data)) if writing => {
                data.borrow_mut().write(offset, count, mem, a)?
            }
            File::Node(Node::Written(data)) => {
                let start = offset as usize;
                mem.write(a, &data.borrow().bytes[start..start + count as usize]);
            }
            File::Node(Node::Firmware(slot, _)) if !writing => {
                let mut bytes = vec![0; count as usize];
                mem.files
                    .source
                    .as_mut()
                    .ok_or(-5)?
                    .read_at(*slot, offset, &mut bytes)
                    .map_err(|_| -5)?;
                mem.write(a, &bytes);
            }
            _ => return Err(-9),
        }
        if !positional {
            self.position.set(offset + count as u64)
        }
        Ok(count as i32)
    }
}

//! ARM Linux readv and writev use pairs of 32-bit addresses and lengths.
use super::{Descriptors, Wait};
use crate::{clock::Clock, memory::AddressSpace};
use arm32_cpu::Memory;

impl Descriptors {
    pub fn transfer_vectors(
        &mut self,
        nr: u32,
        args: [u32; 6],
        mem: &mut AddressSpace,
        clock: &Clock,
    ) -> Option<Result<u32, Wait>> {
        let [fd, vectors, count, ..] = args;
        if count > 1024 {
            return Some(Ok((-22i32) as u32));
        }
        if !mem.accessible(vectors, count * 8) {
            return Some(Ok((-14i32) as u32));
        }
        let scalar = if nr == 145 { 3 } else { 4 };
        let mut total = 0;
        for i in 0..count {
            let base = vectors + i * 8;
            let address = mem.r32(base);
            let length = mem.r32(base + 4);
            if length == 0 {
                continue;
            }
            if length > i32::MAX as u32 - total {
                return Some(Ok(if total == 0 { (-22i32) as u32 } else { total }));
            }
            let result = self.transfer(scalar, [fd, address, length, 0, 0, 0], mem, clock);
            match result {
                Some(Ok(bytes)) if bytes <= length => {
                    total += bytes;
                    if bytes < length {
                        break;
                    }
                }
                // After partial progress, returning Wait would replay earlier
                // writes when the guest scheduler retries this instruction.
                _ if total > 0 => break,
                _ => return result,
            }
        }
        Some(Ok(total))
    }
}

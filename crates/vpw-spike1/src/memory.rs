//! Virtual layout from PinMAME spike1_memory.h. A 512 MiB address
//! range must not imply a 512 MiB allocation on a wasm32 host.
use arm32_cpu::Memory;

pub(crate) const PAGE: u32 = 4096;
pub(crate) const HEAP_LIMIT: u32 = 0x0800_0000;
const LOW_LIMIT: u32 = 0x2000_0000;
pub(crate) const STACK_TOP: u32 = 0xbf00_0000;
const STACK_SIZE: u32 = 0x0080_0000;
const KUSER: u32 = 0xffff_0000;
type Page = [u8; PAGE as usize];

pub(crate) struct AddressSpace {
    pages: Vec<Option<Box<Page>>>,
    helpers: Box<Page>,
    heap_base: u32,
    heap_end: u32,
    mapped_end: u32,
    pub fault: Option<u32>,
}

impl AddressSpace {
    pub fn new(image_end: u32) -> Self {
        let heap_base = image_end.next_multiple_of(PAGE);
        let mut memory = Self {
            pages: vec![None; ((LOW_LIMIT + STACK_SIZE) / PAGE) as usize],
            helpers: Box::new([0; PAGE as usize]),
            heap_base,
            heap_end: heap_base,
            mapped_end: HEAP_LIMIT,
            fault: None,
        };
        // Linux ARM user helpers: barrier, compare-and-exchange, TLS, version.
        memory.helper(0xfa0, &[0xe1a0_f00e]);
        memory.helper(
            0xfc0,
            &[
                0xe592_3000,
                0xe053_3000,
                0x0582_1000,
                0xe273_0000,
                0xe1a0_f00e,
            ],
        );
        memory.helper(0xfe0, &[0xe59f_0008, 0xe1a0_f00e]);
        memory.helper(0xffc, &[2]);
        memory
    }

    fn helper(&mut self, offset: usize, code: &[u32]) {
        for (dest, value) in self.helpers[offset..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(code)
        {
            dest.copy_from_slice(&value.to_le_bytes());
        }
    }

    pub fn set_tls(&mut self, pointer: u32) {
        self.helper(0xff0, &[pointer]);
    }

    pub fn brk(&mut self, request: u32) -> u32 {
        if (self.heap_base..=HEAP_LIMIT).contains(&request) {
            if request < self.heap_end {
                let pages = |end: u32| end.div_ceil(PAGE) as usize;
                self.pages[pages(request)..pages(self.heap_end)].fill(None);
            }
            self.heap_end = request;
        }
        self.heap_end
    }

    pub fn map_anonymous(&mut self, bytes: u32) -> Option<u32> {
        let start = self.mapped_end;
        let end = start.checked_add(bytes.checked_next_multiple_of(PAGE)?)?;
        if end <= start || end > LOW_LIMIT {
            return None;
        }
        self.mapped_end = end;
        Some(start)
    }

    fn index(&self, addr: u32) -> Option<usize> {
        let offset = if (PAGE..self.heap_end.next_multiple_of(PAGE)).contains(&addr)
            || (HEAP_LIMIT..self.mapped_end).contains(&addr)
        {
            addr
        } else if (STACK_TOP - STACK_SIZE..STACK_TOP).contains(&addr) {
            LOW_LIMIT + (addr - (STACK_TOP - STACK_SIZE))
        } else {
            return None;
        };
        Some((offset / PAGE) as usize)
    }

    fn read<const N: usize>(&mut self, addr: u32) -> [u8; N] {
        let offset = (addr % PAGE) as usize;
        if offset + N > PAGE as usize {
            return std::array::from_fn(|i| self.r8(addr.wrapping_add(i as u32)));
        }
        let page = if (KUSER..KUSER + PAGE).contains(&addr) {
            &self.helpers
        } else if let Some(i) = self.index(addr) {
            let Some(page) = &self.pages[i] else {
                return [0; N];
            };
            page
        } else {
            self.fault.get_or_insert(addr);
            return [0; N];
        };
        let mut bytes = [0; N];
        bytes.copy_from_slice(&page[offset..offset + N]);
        bytes
    }

    pub fn write(&mut self, mut addr: u32, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let Some(i) = self.index(addr) else {
                self.fault.get_or_insert(addr);
                return;
            };
            let page = self.pages[i].get_or_insert_with(|| Box::new([0; PAGE as usize]));
            let offset = (addr % PAGE) as usize;
            let len = bytes.len().min(page.len() - offset);
            page[offset..offset + len].copy_from_slice(&bytes[..len]);
            bytes = &bytes[len..];
            addr += len as u32;
        }
    }
}

impl Memory for AddressSpace {
    fn r8(&mut self, addr: u32) -> u8 {
        self.read::<1>(addr)[0]
    }
    fn r16(&mut self, addr: u32) -> u16 {
        u16::from_le_bytes(self.read(addr))
    }
    fn r32(&mut self, addr: u32) -> u32 {
        u32::from_le_bytes(self.read(addr))
    }
    fn w8(&mut self, addr: u32, val: u8) {
        self.write(addr, &[val]);
    }
    fn w16(&mut self, addr: u32, val: u16) {
        self.write(addr, &val.to_le_bytes());
    }
    fn w32(&mut self, addr: u32, val: u32) {
        self.write(addr, &val.to_le_bytes());
    }
}

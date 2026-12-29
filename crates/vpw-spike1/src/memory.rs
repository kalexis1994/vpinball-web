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

pub(crate) mod files;
pub(crate) struct AddressSpace<'a> {
    pub files: files::Mappings<'a>,
    pages: Vec<Option<Box<Page>>>,
    helpers: Box<Page>,
    heap_base: u32,
    heap_end: u32,
    free: Vec<std::ops::Range<u32>>,
    pub fault: Option<u32>,
}

impl AddressSpace<'_> {
    pub fn new(image_end: u32) -> Self {
        let heap_base = image_end.next_multiple_of(PAGE);
        let mut memory = Self {
            files: files::Mappings::default(),
            pages: vec![None; ((LOW_LIMIT + STACK_SIZE) / PAGE) as usize],
            helpers: Box::new([0; PAGE as usize]),
            heap_base,
            heap_end: heap_base,
            free: std::iter::once(HEAP_LIMIT..LOW_LIMIT).collect(),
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
        if bytes == 0 {
            return None;
        }
        let length = bytes.checked_next_multiple_of(PAGE)?;
        let index = self
            .free
            .iter()
            .position(|span| span.end - span.start >= length)?;
        let start = self.free[index].start;
        self.free[index].start += length;
        if self.free[index].is_empty() {
            self.free.remove(index);
        }
        Some(start)
    }

    pub fn unmap(&mut self, base: u32, length: u32) -> Result<u32, i32> {
        if length == 0 || !base.is_multiple_of(PAGE) {
            return Err(-22);
        }
        let end = base
            .checked_add(length)
            .and_then(|n| n.checked_next_multiple_of(PAGE))
            .ok_or(-22)?;
        if base >= LOW_LIMIT {
            return self.files.unmap(base, end);
        }
        if base < HEAP_LIMIT || end > LOW_LIMIT {
            return Err(-22);
        }
        self.pages[(base / PAGE) as usize..(end / PAGE) as usize].fill(None);
        let first = self.free.partition_point(|span| span.end < base);
        let last = self.free.partition_point(|span| span.start <= end);
        let mut merged = base..end;
        for span in &self.free[first..last] {
            merged.start = merged.start.min(span.start);
            merged.end = merged.end.max(span.end);
        }
        self.free.splice(first..last, std::iter::once(merged));
        Ok(0)
    }

    fn mapped(&self, first: u32, last: u32) -> bool {
        if first < HEAP_LIMIT || last >= LOW_LIMIT {
            return false;
        }
        let i = self.free.partition_point(|span| span.end <= first);
        self.free.get(i).is_none_or(|span| span.start > last)
    }

    pub fn accessible(&self, address: u32, length: u32) -> bool {
        if length == 0 {
            return true;
        }
        let Some(end) = address.checked_add(length - 1) else {
            return false;
        };
        (address >= PAGE && end < self.heap_end.next_multiple_of(PAGE))
            || self.mapped(address, end)
            || (address >= STACK_TOP - STACK_SIZE && end < STACK_TOP)
    }

    /// Inspect guest RAM without allocating pages, reading files or raising a guest fault.
    pub fn peek(&self, address: u32) -> Option<u8> {
        let page = &self.pages[self.index(address)?];
        Some(
            page.as_ref()
                .map_or(0, |bytes| bytes[(address % PAGE) as usize]),
        )
    }

    pub fn copy_out(&mut self, address: u32, bytes: &[u8]) -> Result<i32, i32> {
        if !self.accessible(address, bytes.len() as u32) {
            return Err(-14);
        }
        self.write(address, bytes);
        Ok(0)
    }

    pub fn path(&mut self, address: u32) -> Result<String, i32> {
        let mut bytes = Vec::new();
        for offset in 0..4096 {
            let pointer = address.wrapping_add(offset);
            if self.index(pointer).is_none() {
                return Err(-14);
            }
            let byte = self.r8(pointer);
            if byte == 0 {
                return String::from_utf8(bytes).map_err(|_| -2);
            }
            bytes.push(byte);
        }
        Err(-36)
    }

    fn index(&self, addr: u32) -> Option<usize> {
        let offset = if (PAGE..self.heap_end.next_multiple_of(PAGE)).contains(&addr)
            || self.mapped(addr, addr)
        {
            addr
        } else if (STACK_TOP - STACK_SIZE..STACK_TOP).contains(&addr) {
            LOW_LIMIT + (addr - (STACK_TOP - STACK_SIZE))
        } else {
            return None;
        };
        Some((offset / PAGE) as usize)
    }

    // A resident page is always mapped. Both unmap and brk discard its slot
    // before returning the range to the allocator. Re-read the word on every
    // fetch so guest stores are immediately visible, even for generated code.
    #[inline(always)]
    fn resident_index(addr: u32) -> Option<usize> {
        let offset = if addr < LOW_LIMIT {
            addr
        } else if (STACK_TOP - STACK_SIZE..STACK_TOP).contains(&addr) {
            LOW_LIMIT + (addr - (STACK_TOP - STACK_SIZE))
        } else {
            return None;
        };
        Some((offset / PAGE) as usize)
    }

    #[inline(always)]
    pub fn resident_word(&self, aligned: u32) -> Option<u32> {
        if aligned & 3 != 0 {
            return None;
        }
        let page = self.pages[Self::resident_index(aligned)?].as_ref()?;
        let offset = (aligned % PAGE) as usize;
        Some(u32::from_le_bytes(
            page[offset..offset + 4].try_into().unwrap(),
        ))
    }

    #[inline(always)]
    pub fn load_word(&mut self, address: u32) -> u32 {
        let aligned = address & !3;
        let value = self
            .resident_word(aligned)
            .unwrap_or_else(|| self.r32(aligned));
        value.rotate_right((address & 3) * 8)
    }

    #[inline]
    pub fn store_word(&mut self, address: u32, value: u32) {
        let aligned = address & !3;
        if let Some(index) = Self::resident_index(aligned)
            && let Some(page) = &mut self.pages[index]
        {
            let offset = (aligned % PAGE) as usize;
            page[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        } else {
            self.w32(aligned, value);
        }
    }

    #[inline]
    fn read<const N: usize>(&mut self, addr: u32) -> [u8; N] {
        let offset = (addr % PAGE) as usize;
        if offset + N > PAGE as usize {
            return std::array::from_fn(|i| self.r8(addr.wrapping_add(i as u32)));
        }
        let page = if let Some(index) = Self::resident_index(addr)
            && let Some(page) = &self.pages[index]
        {
            page
        } else if (KUSER..KUSER + PAGE).contains(&addr) {
            &self.helpers
        } else if (LOW_LIMIT..STACK_TOP - STACK_SIZE).contains(&addr) {
            let Some(page) = self.files.page(addr) else {
                self.fault.get_or_insert(addr);
                return [0; N];
            };
            page
        } else {
            if self.index(addr).is_none() {
                self.fault.get_or_insert(addr);
            }
            return [0; N];
        };
        let mut bytes = [0; N];
        bytes.copy_from_slice(&page[offset..offset + N]);
        bytes
    }

    #[inline]
    fn store_small<const N: usize>(&mut self, addr: u32, bytes: [u8; N]) {
        let offset = (addr % PAGE) as usize;
        if offset + N <= PAGE as usize
            && let Some(index) = Self::resident_index(addr)
            && let Some(page) = &mut self.pages[index]
        {
            page[offset..offset + N].copy_from_slice(&bytes);
        } else {
            self.write(addr, &bytes);
        }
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

impl Memory for AddressSpace<'_> {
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
        self.store_small(addr, [val]);
    }
    fn w16(&mut self, addr: u32, val: u16) {
        self.store_small(addr, val.to_le_bytes());
    }
    fn w32(&mut self, addr: u32, val: u32) {
        self.write(addr, &val.to_le_bytes());
    }
}

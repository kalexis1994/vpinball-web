//! Static ELF32 loader and ARM Linux initial stack (spike1_linux.cpp).
use crate::memory::{AddressSpace, HEAP_LIMIT, PAGE, STACK_TOP};
use arm32_cpu::Memory;

pub(crate) struct Executable<'a> {
    pub memory: AddressSpace<'a>,
    pub entry: u32,
    pub stack: u32,
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed ELF record"),
    )
}

fn half(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

pub(crate) fn load<'a>(bytes: &[u8], folder: &str) -> Result<Executable<'a>, String> {
    if bytes.len() < 52
        || !bytes.starts_with(b"\x7fELF\x01\x01\x01")
        || half(bytes, 16) != 2
        || half(bytes, 18) != 40
        || word(bytes, 20) != 1
        || half(bytes, 40) != 52
        || half(bytes, 42) != 32
    {
        return Err("expected a static, little-endian ARM ELF32 executable".into());
    }
    let entry = word(bytes, 24);
    let start = word(bytes, 28) as usize;
    let count = half(bytes, 44) as usize;
    if !(1..=128).contains(&count) || start < 52 {
        return Err("invalid ELF program header table".into());
    }
    let headers = bytes
        .get(start..)
        .and_then(|s| s.get(..count * 32))
        .ok_or("truncated ELF program headers")?;
    let mut segments = Vec::new();
    let mut phdr = 0;
    let mut end = 0;
    let mut executable_entry = false;
    for header in headers.as_chunks::<32>().0 {
        match word(header, 0) {
            1 => (),
            3 => return Err("SPIKE 1 does not support PT_INTERP".into()),
            _ => continue,
        }
        let offset = word(header, 4);
        let address = word(header, 8);
        let file_size = word(header, 16);
        let size = word(header, 20);
        let flags = word(header, 24);
        let limit = address.checked_add(size).ok_or("ELF address overflow")?;
        if address < PAGE || limit > HEAP_LIMIT || file_size > size {
            return Err("ELF segment outside guest program memory".into());
        }
        let data = bytes
            .get(offset as usize..)
            .and_then(|s| s.get(..file_size as usize))
            .ok_or("truncated ELF segment")?;
        if size == 0 {
            continue;
        }
        if segments
            .iter()
            .any(|&(base, stop, _)| base < limit && address < stop)
        {
            return Err("overlapping ELF segments".into());
        }
        if offset as usize <= start && start + headers.len() <= offset as usize + data.len() {
            phdr = address + (start as u32 - offset);
        }
        let pc = entry & !1;
        let width = if entry & 1 == 1 { 2 } else { 4 };
        executable_entry |= flags & 1 != 0
            && pc.is_multiple_of(width)
            && pc >= address
            && pc
                .checked_add(width)
                .is_some_and(|next| next <= address + file_size);
        end = end.max(limit);
        segments.push((address, limit, data));
    }
    if !executable_entry {
        return Err("ELF entry is outside executable code".into());
    }
    let mut memory = AddressSpace::new(end);
    for (address, _, data) in segments {
        memory.write(address, data);
    }
    let stack = build_stack(&mut memory, folder, entry, phdr, count as u32);
    if memory.fault.is_some() {
        return Err("invalid initial guest mapping".into());
    }
    Ok(Executable {
        memory,
        entry,
        stack,
    })
}

fn build_stack(memory: &mut AddressSpace, folder: &str, entry: u32, phdr: u32, count: u32) -> u32 {
    let mut cursor = STACK_TOP;
    let mut push = |bytes: &[u8]| {
        cursor -= bytes.len() as u32;
        memory.write(cursor, bytes);
        cursor
    };
    let program = format!("/games/{folder}/game\0");
    let execfn = push(program.as_bytes());
    let env = [
        "HOME=/root\0",
        "PATH=/bin:/usr/bin:/usr/local/bin\0",
        "LANG=C\0",
        "LC_ALL=C\0",
        "GAMES_PATH=/games\0",
    ]
    .map(|value| push(value.as_bytes()));
    let argv = push(program.as_bytes());
    let platform = push(b"v5l\0");
    // Deterministic AT_RANDOM bytes matching PinMAME's test environment.
    let random = push(&[
        0x3c, 0x91, 7, 0xe2, 0x5a, 0x6d, 0xb4, 0x18, 0xc7, 0x2f, 0x80, 0x4e, 0x93, 0x15, 0xa9, 0x66,
    ]);
    let mut words = vec![1, argv, 0];
    words.extend(env);
    words.push(0);
    for pair in [
        [3, phdr],
        [4, 32],
        [5, count],
        [6, PAGE],
        [7, 0],
        [8, 0],
        [9, entry],
        [11, 0],
        [12, 0],
        [13, 0],
        [14, 0],
        [23, 0],
        [17, 100],
        [16, 0x97],
        [26, 0],
        [25, random],
        [15, platform],
        [31, execfn],
        [0, 0],
    ] {
        words.extend(pair);
    }
    let sp = ((cursor & !15) - 4 * words.len() as u32) & !7;
    for (i, word) in words.into_iter().enumerate() {
        memory.w32(sp + i as u32 * 4, word);
    }
    sp
}

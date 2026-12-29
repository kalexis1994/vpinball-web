//! Normalize the SDK's per-board devices before assigning manual numbers.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Device {
    pub row: u32,
    pub node: u8,
    pub position: u16,
    pub kind: u16,
}

pub(super) fn decode(
    mem: &mut AddressSpace,
    symbols: &BTreeMap<&str, (u32, u32)>,
    rows: &[u32],
    addresses: &[u8],
) -> Vec<Device> {
    // SDKs put the type either before or after the pin position. A pin
    // can itself be 2, 4 or 7, so compare the complete tables as PinMAME does.
    let mut count_types = |offset| {
        rows.iter()
            .filter(|&&row| matches!(mem.r16(row + offset), 2 | 4 | 7))
            .count()
    };
    let (kind_at, pin_at) = if count_types(20) > count_types(18) {
        (20, 18)
    } else {
        (18, 22)
    };
    let inputs = compiled_inputs(mem, symbols);
    rows.iter()
        .map(|&row| {
            let board = mem.r16(row + 16) as usize;
            let mut node = addresses.get(board).copied().unwrap_or(0);
            let mut position = mem.r16(row + pin_at);
            let kind = mem.r16(row + kind_at);
            // A few inputs (including Primus slam tilt) differ from the switch
            // test labels. Use the pins actually sampled by the program.
            if kind == 7
                && let Some(pins) = inputs.get(&mem.r16(row + 8))
                && !pins.contains(&(node, position))
            {
                (node, position) = *pins.iter().find(|p| p.0 == node).unwrap_or(&pins[0]);
            }
            Device {
                row,
                node,
                position,
                kind,
            }
        })
        .collect()
}

fn compiled_inputs(
    mem: &mut AddressSpace,
    symbols: &BTreeMap<&str, (u32, u32)>,
) -> BTreeMap<u16, Vec<(u8, u16)>> {
    let mut inputs = BTreeMap::new();
    let Some(&(base, size)) = symbols.get("g_node_data") else {
        return inputs;
    };
    if !(8..=65536).contains(&size) || !mem.accessible(base, size) {
        return inputs;
    }
    let mut nodes = BTreeMap::new();
    for i in 1..size / 4 {
        let word = base + 4 * i;
        nodes
            .entry(mem.r32(word))
            .or_insert_with(|| mem.r8(word - 4));
    }
    for (&name, &(map, size)) in symbols {
        if !name.starts_with("g_smap_") {
            continue;
        }
        let Some(&node) = nodes.get(&map) else {
            continue;
        };
        let entries = size.saturating_sub(0x54);
        if node > 127
            || entries < 64 * 8
            || !entries.is_multiple_of(64)
            || !mem.accessible(map, entries)
        {
            continue;
        }
        for pin in 0..64 {
            let row = map + pin * (entries / 64);
            let word = mem.r32(row);
            let mask = mem.r16(row + 4);
            if word > 255 || !mask.is_power_of_two() {
                continue;
            }
            let first = if word < 16 { 1 } else { 129 };
            let number = first + (word & 15) * 16 + mask.trailing_zeros();
            inputs
                .entry(number as u16)
                .or_insert_with(Vec::new)
                .push((node, pin as u16));
        }
    }
    inputs
}

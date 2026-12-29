//! Discover the board layout and firmware records through the guest's ELF32 symbols.
//! The runtime image list layout depends on the SDK used to build the game.
use super::NodeBus;
use crate::{Game, memory::AddressSpace};
use arm32_cpu::Memory;
use std::collections::BTreeMap;

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn symbols(elf: &[u8]) -> BTreeMap<&str, (u32, u32)> {
    let mut map = BTreeMap::new();
    let half = |at: usize| u16::from_le_bytes([elf[at], elf[at + 1]]) as usize;
    if elf.len() < 52 || half(46) != 40 || half(48) > 4096 {
        return map;
    }
    let Some(headers) = elf
        .get(word(elf, 32) as usize..)
        .and_then(|s| s.get(..half(48) * 40))
    else {
        return map;
    };
    let section = |header: &[u8]| {
        elf.get(word(header, 16) as usize..)?
            .get(..word(header, 20) as usize)
    };
    let headers = headers.as_chunks::<40>().0;
    for header in headers {
        if word(header, 4) != 2 || word(header, 36) != 16 {
            continue;
        }
        let Some(strings) = headers
            .get(word(header, 24) as usize)
            .and_then(|h| section(h))
        else {
            continue;
        };
        let Some(entries) = section(header) else {
            continue;
        };
        for entry in entries.as_chunks::<16>().0.iter().take(100_000) {
            let Some(rest) = strings.get(word(entry, 0) as usize..) else {
                continue;
            };
            let Some(end) = rest.iter().take(128).position(|&b| b == 0) else {
                continue;
            };
            if let Ok(name) = std::str::from_utf8(&rest[..end])
                && word(entry, 4) != 0
            {
                map.insert(name, (word(entry, 4), word(entry, 8)));
            }
        }
        break;
    }
    map
}

#[derive(Default)]
pub(super) struct Images {
    base: u32,
    stride: u32,
    kind_offset: u32,
    next_offset: u32,
    head: u32,
    parts: Vec<u32>,
}
#[derive(Default)]
pub(super) struct Image {
    pub version: [u8; 3],
    pub part: u32,
    pub checksum: u16,
}

impl Images {
    pub fn lookup(&self, mem: &mut AddressSpace, node: u8) -> Option<Image> {
        if self.base == 0 || self.head == 0 || self.kind_offset + 4 > self.stride {
            return None;
        }
        let field = self
            .base
            .checked_add(u32::from(node) * self.stride + self.kind_offset)?;
        if !mem.accessible(field, 4) || !mem.accessible(self.head, 4) {
            return None;
        }
        let kind = mem.r32(field);
        if kind == 0 {
            return None;
        }
        let mut record = mem.r32(self.head);
        for _ in 0..64 {
            if record == 0 || !mem.accessible(record, self.next_offset + 4) {
                break;
            }
            if mem.r32(record) == kind {
                let key = mem.r32(record + 4).checked_sub(1)?;
                return Some(self.image(mem, record, *self.parts.get(key as usize)?));
            }
            record = mem.r32(record + self.next_offset);
        }
        None
    }

    fn image(&self, mem: &mut AddressSpace, record: u32, part: u32) -> Image {
        let mut image = Image {
            part,
            ..Image::default()
        };
        let (content, offset) = if self.next_offset == 56 {
            if mem.r32(record + 40) != 1 {
                return image;
            }
            if mem.r32(record + 32) != 0 {
                image.version = std::array::from_fn(|i| mem.r8(record + 16 + 2 * i as u32));
                return image;
            }
            let offset = mem.r32(record + 44);
            if mem.r32(record + 48).saturating_sub(offset) < 12 {
                return image;
            }
            (mem.r32(record + 28), offset)
        } else {
            image.checksum = mem.r16(record + 24);
            (mem.r32(record + 12), mem.r32(record + 16))
        };
        if content != 0
            && let Some(address) = content.checked_add(offset).and_then(|n| n.checked_add(9))
            && mem.accessible(address, 3)
        {
            image.version = std::array::from_fn(|i| mem.r8(address + i as u32));
        }
        image
    }
}

fn part(chip: &str) -> u32 {
    match chip {
        "LPC1112_101" => 0x042d502b,
        "LPC1112_201" => 0x0425502b,
        "LPC1113_302" => 0x2532102b,
        "LPC1124_303" => 0x00140040,
        "LPC1313" => 0x2c40102b,
        _ => 0,
    }
}

pub(super) fn rows(mem: &mut AddressSpace, descriptor: u32, min: u32) -> Vec<u32> {
    if !mem.accessible(descriptor, 12) {
        return vec![];
    }
    let (base, count, stride) = (
        mem.r32(descriptor),
        mem.r32(descriptor + 4),
        mem.r32(descriptor + 8),
    );
    if count > 4096 || !(min..=512).contains(&stride) || !mem.accessible(base, count * stride) {
        return vec![];
    }
    (0..count).map(|i| base + i * stride).collect()
}

impl NodeBus {
    pub(crate) fn discover(&mut self, game: Game, elf: &[u8], mem: &mut AddressSpace) {
        let symbols = symbols(elf);
        let address = |name: &str| symbols.get(name).map_or(0, |s| s.0);
        self.packed_leds = address("_Z23NODEBUS_SetLEDMultiple2hhPhS_S_") != 0
            || address("_Z23NODEBUS_SetLEDMultiple2hhhPhS_S_") != 0;
        // PinMAME's SPIKE1_ENCODER_MOTOR entry for the Slimer mechanism.
        if game.folder == "ghostbusters_le" {
            self.limits.insert((8, 0), [-6.0, 96.0]);
        }
        let mut chips = Vec::new();
        for &(name, _, _) in game.files {
            let Some((family, version)) =
                name.strip_suffix(".hex").and_then(|n| n.rsplit_once('-'))
            else {
                continue;
            };
            if let Some((_, chip)) = family.rsplit_once('-')
                && chip.starts_with("LPC")
            {
                chips.push(chip)
            }
            if family.starts_with("netbridge-") {
                for (byte, field) in self.bridge_version.iter_mut().zip(version.split('_')) {
                    *byte = field.parse().unwrap_or(0)
                }
            }
        }
        chips.sort_unstable();
        chips.dedup();
        let layout = &mut self.images;
        layout.parts = chips.into_iter().map(part).collect();
        layout.head = address("node_board_runtime_hex_image_list_head");
        layout.kind_offset = 88;
        // As in PinMAME's node_image_for, inspect the list traversal's
        // LDR r3, [r3, #next]. The initial load at offset zero reads the head.
        layout.next_offset = 28;
        let lookup = address("_Z50node_board_runtime_hex_image_manager_get_image_pdijj");
        if lookup != 0 && mem.accessible(lookup, 64) {
            for pc in (lookup..lookup + 64).step_by(4) {
                let op = mem.r32(pc);
                if op >> 12 == 0xe5933 && matches!(op & 4095, 28 | 56) {
                    layout.next_offset = op & 4095;
                    break;
                }
            }
        }
        // The SDK emits the block base in an ARM literal pool and the stride
        // as an immediate. Both differ between builds of the same program.
        let function = address("_Z33sys_node_board_get_next_block_ptrh");
        if mem.accessible(function, 0x54) {
            for pc in (function..function + 0x54).step_by(4) {
                let op = mem.r32(pc);
                if op == 0xe12fff1e {
                    break;
                }
                let literal = pc + 8 + (op & 4095);
                if op >> 12 == 0xe59f1 && layout.base == 0 && mem.accessible(literal, 4) {
                    layout.base = mem.r32(literal)
                }
                if (op >> 12 == 0xe3a03 || op >> 8 == 0xe28330) && op & 255 >= 64 {
                    layout.stride = op & 255
                }
            }
        }
        let update = address("_Z32node_update_runtime_hex_image_idP18node_board_block_s");
        if mem.accessible(update, 32) {
            for pc in (update..update + 32).step_by(4) {
                let op = mem.r32(pc);
                if op >> 12 == 0xe5943 {
                    layout.kind_offset = op & 4095;
                    break;
                }
            }
        }
        let types = rows(mem, address("node_board_type_table"), 8);
        let boards = rows(mem, address("node_board_table"), 16);
        let upper = boards.iter().any(|&b| mem.r32(b + 12) >= 65536);
        let mut addresses = Vec::new();
        for row in boards {
            let id = mem.r32(row + 12);
            let node = (if upper { id >> 16 } else { id }) as u8 & 127;
            addresses.push(node);
            if node != 0 && !self.order.contains(&node) {
                self.order.push(node)
            }
            if upper && let Some(&kind) = types.get((id & 65535) as usize) {
                self.board(node).part = mem.r32(kind + 4)
            }
        }
        let count = address("hook_balls_installed_in_game");
        let balls = if mem.accessible(count, 1) {
            mem.r8(count)
        } else {
            1
        };
        let switches = rows(mem, address("switch_table"), 18);
        let dedicated = rows(mem, address("switch_dedicated_table"), 18);
        let mut trough = Vec::new();
        let devices = rows(mem, address("node_board_device_table"), 24);
        let devices = super::devices::decode(mem, &symbols, &devices, &addresses);
        self.wiring = super::Wiring::load(mem, &symbols, &devices);
        for super::devices::Device {
            row,
            node,
            position,
            kind,
        } in devices
        {
            let number = mem.r16(row + 8);
            if !matches!(kind, 4 | 7) || position >= 96 {
                continue;
            }
            let ptr = mem.r32(row + 12);
            let name = if mem.accessible(ptr, 4) {
                let text = mem.r32(ptr);
                mem.path(text).unwrap_or_default().to_ascii_uppercase()
            } else {
                String::new()
            };
            if kind == 4 {
                if name.contains("BACKWARD") || name.contains("FORWARD") {
                    self.board(node).directions.insert(
                        position as u8,
                        if name.contains("BACKWARD") { -1 } else { 1 },
                    );
                }
                continue;
            }
            if position >= 64 {
                continue;
            }
            let index = number as usize;
            let flags = switches
                .get(index)
                .or_else(|| index.checked_sub(129).and_then(|n| dedicated.get(n)))
                .map_or(0, |row| mem.r16(row + 16));
            let bit = 1u64 << position;
            let board = self.board(node);
            if flags & 4 != 0 {
                board.active_high |= bit
            }
            if name.contains("TROUGH") {
                let key = name
                    .split_once("TROUGH ")
                    .and_then(|(_, n)| n.trim().parse::<u16>().ok())
                    .unwrap_or(1000);
                trough.push((key, node, bit));
            } else if flags & 128 != 0 || name.contains("INTERLOCK") || name.contains("DC SENSE") {
                board.closed |= bit
            }
        }
        trough.sort_by_key(|entry| entry.0);
        for (_, node, bit) in trough.into_iter().take(if (1..=12).contains(&balls) {
            balls as usize
        } else {
            1
        }) {
            self.board(node).closed |= bit;
        }
    }
}

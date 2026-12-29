//! Translate SDK device indices to the switch, driver and light references
//! used by table scripts. Layouts match the 0.28 and 0.52 node SDKs.
use super::discovery::rows;
use crate::{Process, memory::AddressSpace};
use arm32_cpu::Memory;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
struct Pin {
    node: u8,
    index: u8,
}

#[derive(Default)]
pub(super) struct Wiring {
    switches: BTreeMap<u16, Pin>,
    lamps: BTreeMap<u16, Pin>,
    coils: BTreeMap<u16, Pin>,
    flippers: Vec<(usize, u16)>,
}

impl Wiring {
    pub fn load(
        mem: &mut AddressSpace,
        symbols: &BTreeMap<&str, (u32, u32)>,
        devices: &[u32],
        addresses: &[u8],
    ) -> Self {
        let mut map = Self::default();
        let symbol = |name: &str| symbols.get(name).copied().unwrap_or_default();
        let pin = |mem: &mut AddressSpace, index: u16, kind: u16| -> Option<Pin> {
            let &device = devices.get(index as usize)?;
            if mem.r16(device + 18) != kind {
                return None;
            }
            let node = *addresses.get(mem.r16(device + 16) as usize)?;
            let index = mem.r16(device + 22);
            let limit = match kind {
                2 => 16,
                4 => 96,
                _ => 64,
            };
            (index < limit).then_some(Pin {
                node,
                index: index as u8,
            })
        };
        let switch_table = symbol("node_board_device_sw_table").0;
        let switches = rows(mem, switch_table, 36);
        if switches.len() > 1 {
            let stride = mem.r32(switch_table + 8);
            for layout in 0..3 {
                for &row in switches.iter().skip(1) {
                    let end = row + stride;
                    let (index, number) = match layout {
                        0 => (mem.r16(end - 18), mem.r16(end - 20)),
                        1 => (mem.r16(end - 24), mem.r16(end - 4)),
                        _ => (mem.r16(end - 22), mem.r16(end - 24)),
                    };
                    if let Some(input) = pin(mem, index, 7) {
                        let offset = if input.node == 0 { 100 } else { 0 };
                        if let Some(id) = number.checked_add(offset) {
                            map.switches.insert(id, input);
                        }
                    }
                }
                if !map.switches.is_empty() {
                    break;
                }
            }
        }
        for &row in rows(mem, symbol("node_board_device_led_table").0, 20)
            .iter()
            .skip(1)
        {
            let index = mem.r16(row + 14);
            if mem.r16(row + 16) & 8 == 0
                && let Some(output) = pin(mem, index, 4)
            {
                map.lamps.insert(mem.r16(row + 12), output);
            }
        }
        let (base, size) = symbol("node_board_device_cl_table_data");
        let count_at = symbol("NODE_BOARD_DEVICE_CL_TABLE_DATA_ENTRY_COUNT").0;
        if !mem.accessible(count_at, 4) || !mem.accessible(base, size) {
            return map;
        }
        let count = mem.r32(count_at);
        if !(1..=4096).contains(&count) {
            return map;
        }
        let stride = size / count;
        let (index_at, number_at) = match stride {
            52.. => (32, 48),
            28 => (20, 24),
            _ => return map,
        };
        let mut numbers = BTreeMap::new();
        for i in 1..count {
            let entry = base + i * stride;
            numbers.insert(
                mem.r16(entry + index_at),
                mem.r8(entry + number_at + 2) as u16,
            );
        }
        let mut extra = 51;
        for (i, &row) in devices.iter().enumerate() {
            let Some(output) = pin(mem, i as u16, 2) else {
                continue;
            };
            let number = numbers
                .get(&(i as u16))
                .copied()
                .unwrap_or_else(|| mem.r16(row + 8));
            let sol = if (1..=32).contains(&number) {
                number
            } else {
                extra += 1;
                extra - 1
            };
            map.coils.insert(sol, output);
            let ptr = mem.r32(row + 12);
            if !mem.accessible(ptr, 4) {
                continue;
            }
            let name = mem.r32(ptr);
            let label = mem.path(name).unwrap_or_default().to_ascii_uppercase();
            match label.trim() {
                "LEFT FLIPPER" | "LEFT FLIPPER POWER" | "LEFT FLIPPER HOLD" => {
                    map.flippers.push((48, sol))
                }
                "RIGHT FLIPPER" | "RIGHT FLIPPER POWER" | "RIGHT FLIPPER HOLD" => {
                    map.flippers.push((46, sol))
                }
                _ => (),
            }
        }
        map
    }
}

impl Process<'_> {
    pub fn set_switch(&mut self, number: u16, closed: bool) -> bool {
        let bus = &mut self.descriptors.nodes;
        let Some(&pin) = bus.wiring.switches.get(&number) else {
            return false;
        };
        bus.set_switch(pin.node, pin.index, closed, self.clock.now());
        if pin.node == 0 {
            let (closed, polarity) = bus.cpu_inputs();
            self.set_cpu_inputs(closed, polarity);
        }
        true
    }
    pub fn switch_closed(&self, number: u16) -> bool {
        let bus = &self.descriptors.nodes;
        bus.wiring.switches.get(&number).is_some_and(|pin| {
            bus.boards
                .get(&pin.node)
                .is_some_and(|b| b.closed & (1 << pin.index) != 0)
        })
    }
    pub fn lamp_level(&self, number: u16) -> u8 {
        let bus = &self.descriptors.nodes;
        bus.wiring
            .lamps
            .get(&number)
            .map_or(0, |pin| bus.light(pin.node, pin.index, self.clock.now()))
    }
    pub fn take_solenoids(&mut self) -> [u8; 73] {
        let bus = &mut self.descriptors.nodes;
        let now = self.clock.now();
        let mut outputs = [0; 73];
        for (&number, pin) in &bus.wiring.coils {
            if let Some(out) = outputs.get_mut(number as usize)
                && let Some(board) = bus.boards.get_mut(&pin.node)
            {
                *out = board.coils[pin.index as usize]
                    .output(now, board.coil_mask & (1 << pin.index) == 0);
            }
        }
        for &(alias, number) in &bus.wiring.flippers {
            let pin = bus.wiring.coils[&number];
            if let Some(level) = outputs.get(number as usize).copied() {
                outputs[alias] = outputs[alias].max(level);
                outputs[alias - 1] = outputs[alias];
            }
            if let Some(board) = bus.boards.get(&pin.node)
                && board.coil_mask & (1 << pin.index) == 0
                && board.coils[pin.index as usize].armed()
            {
                outputs[33] = 255;
            }
        }
        outputs
    }
    pub fn motor_position(&self, index: usize) -> i16 {
        let bus = &self.descriptors.nodes;
        if let Some(stepper) = index.checked_sub(bus.motors.len()) {
            return bus
                .steppers
                .values()
                .nth(stepper)
                .map_or(0, |m| m.position(self.clock.now()) as i16);
        }
        self.descriptors
            .nodes
            .motors
            .values()
            .nth(index)
            .map_or(0, |m| {
                let bytes = m.status();
                i16::from_le_bytes([bytes[0], bytes[1]])
            })
    }
}

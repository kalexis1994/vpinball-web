//! LCD insert command state. A period is an integer number of node ticks.
#[derive(Default, Clone, Copy)]
struct Channel {
    first: u32,
    last: u32,
    start: u64,
    period: u64,
    repeat: Option<(u32, u32, u16)>,
    visible: bool,
    flags: u8,
}

impl Channel {
    fn frame(self, now: u64) -> u32 {
        let Some(mut step) = now.saturating_sub(self.start).checked_div(self.period) else {
            return self.first;
        };
        if let Some((first, last, loops)) = self.repeat
            && first >= self.first
            && last >= first
        {
            let end = u64::from(last - self.first) + 1;
            let span = u64::from(last - first) + 1;
            if step >= end {
                let offset = step - end;
                let repeats = span * u64::from(loops);
                if loops == 0 || offset < repeats {
                    return first + (offset % span) as u32;
                }
                step -= repeats;
            }
        }
        (u64::from(self.first) + step).min(u64::from(self.first.max(self.last))) as u32
    }
}

#[derive(Default)]
pub(super) struct Insert {
    channels: [Channel; 4],
    pub brightness: u8,
}
impl Insert {
    pub fn frame(&self, now: u64) -> Option<u32> {
        let channel = self.channels[0];
        channel.visible.then(|| channel.frame(now))
    }
    pub fn command(&mut self, data: &[u8], now: u64) -> bool {
        let Some(&sub) = data.first() else {
            return false;
        };
        let channel = &mut self.channels[(sub & 3) as usize];
        let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        match (sub & 0xfc, data.len()) {
            (0 | 0x90, _) if sub == 0 || sub == 0x90 => (),
            (0x80, 2..) => self.brightness = data[1],
            (0xb8, _) => {
                channel.first = channel.frame(now);
                channel.period = 0
            }
            (0x98, 2) => channel.flags = data[1],
            (0x98, 6) => {
                *channel = Channel {
                    first: word(2),
                    visible: true,
                    ..Default::default()
                }
            }
            (0x98, 12 | 22) => {
                *channel = Channel {
                    first: word(2),
                    last: word(6),
                    visible: true,
                    start: now,
                    period: u64::from(u16::from_le_bytes([data[10], data[11]])) * 781250,
                    repeat: (data.len() == 22)
                        .then(|| (word(12), word(16), u16::from_le_bytes([data[20], data[21]]))),
                    flags: 0,
                };
            }
            _ => return false,
        }
        true
    }
}

impl crate::Process<'_> {
    pub fn lcd_insert(&self) -> Option<(u32, u8)> {
        let insert = &self.descriptors.nodes.insert;
        Some((insert.frame(self.clock.now())?, insert.brightness))
    }
}

//! Decode a complete LED command before committing any channel change.
#[derive(Default, Clone, Copy)]
struct Channel {
    from: u8,
    target: u8,
    start: u64,
    end: u64,
}
impl Channel {
    fn at(self, now: u64) -> u8 {
        if now >= self.end {
            return self.target;
        }
        let delta = i64::from(self.target) - i64::from(self.from);
        (i64::from(self.from)
            + delta * now.saturating_sub(self.start) as i64 / (self.end - self.start) as i64)
            as u8
    }
}
pub(super) struct Lights {
    channels: [Channel; 96],
    mask: [u8; 12],
}
impl Default for Lights {
    fn default() -> Self {
        Self {
            channels: [Channel::default(); 96],
            mask: [0; 12],
        }
    }
}
impl Lights {
    pub fn mask(&mut self, data: &[u8]) {
        let n = data.len().min(12);
        self.mask[..n].copy_from_slice(&data[..n]);
    }
    pub fn level(&self, id: u8, now: u64) -> u8 {
        let index = id as usize;
        if index >= 96 || self.mask[index / 8] & (1 << (index % 8)) != 0 {
            return 0;
        }
        self.channels[index].at(now)
    }
    fn set(&mut self, index: usize, target: u8, fade: u8, now: u64) {
        let channel = &mut self.channels[index];
        let end = if fade <= 1 {
            now
        } else {
            now + u64::from(fade) * 16_000_000
        };
        *channel = Channel {
            from: channel.at(now),
            target,
            start: now,
            end,
        }
    }
    pub fn run(&mut self, cmd: u8, data: &[u8], now: u64) -> Option<()> {
        let (first, limit, data) = if cmd == 0xc0 {
            let (bytes, tail) = data.split_first_chunk::<2>()?;
            (u16::from_le_bytes(*bytes) as usize, 96, tail)
        } else {
            ((cmd & 63) as usize, 64, data)
        };
        let (&fade, values) = data.split_first()?;
        let stride = if fade == 255 { 2 } else { 1 };
        if values.is_empty()
            || !values.len().is_multiple_of(stride)
            || first + values.len() / stride > limit
        {
            return None;
        }
        for (i, value) in values.chunks_exact(stride).enumerate() {
            self.set(
                first + i,
                value[stride - 1],
                if stride == 1 { fade } else { value[0] },
                now,
            )
        }
        Some(())
    }
    pub fn packed(&mut self, cmd: u8, data: &[u8], now: u64) -> Option<()> {
        let list = cmd & 32 != 0;
        let times = cmd & 28;
        let mut bytes = data.iter().copied();
        let first = bytes.next()?;
        let mut indices = [0u8; 96];
        let mut count = 0;
        if first & 128 != 0 {
            let range = bytes.next()?;
            let upper = if list { bytes.next()? } else { 255 };
            let (start, end) = (range >> 4, range & 15);
            if end < start || end >= 12 {
                return None;
            }
            let span = end - start + 1;
            for k in 0..span {
                let present = if span <= 8 {
                    k == 0 || k + 1 == span || first & (1 << (k - 1)) != 0
                } else if k <= 3 {
                    first & (1 << k) != 0
                } else {
                    upper & (1 << (k - 4)) != 0
                };
                let bits = if present {
                    bytes.next()?
                } else if first & 64 != 0 {
                    255
                } else {
                    0
                };
                for i in 0..8 {
                    if bits & (1 << i) != 0 {
                        indices[count] = (start + k) * 8 + i;
                        count += 1;
                    }
                }
            }
        } else {
            indices[0] = first;
            count = 1;
            if list {
                loop {
                    let id = bytes.next()?;
                    *indices.get_mut(count)? = id & 127;
                    count += 1;
                    if id & 128 != 0 {
                        break;
                    }
                }
            }
        }
        let mut select = [0u8; 12];
        if first & 128 != 0 && times & 8 != 0 {
            for mask in &mut select[..count.div_ceil(8)] {
                *mask = bytes.next()?
            }
        }
        let mut levels = [0u8; 96];
        let common = match cmd & 3 {
            1 => 255,
            3 if count > 0 => bytes.next()?,
            _ => 0,
        };
        for level in &mut levels[..count] {
            *level = if cmd & 3 == 2 { bytes.next()? } else { common }
        }
        let mut fades = [0u8; 96];
        let main = if times & 16 != 0 { bytes.next()? } else { 0 };
        let second = if times & 12 == 8 { bytes.next()? } else { 0 };
        for (i, fade) in fades[..count].iter_mut().enumerate() {
            let selected = select[i / 8] & (1 << (i % 8)) != 0;
            *fade = if times == 0 || (selected && times & 12 == 12) {
                bytes.next()?
            } else if selected && times & 12 == 8 {
                second
            } else {
                main
            }
        }
        if bytes.next().is_some() || indices[..count].iter().any(|&i| i >= 96) {
            return None;
        }
        for i in 0..count {
            self.set(indices[i] as usize, levels[i], fades[i], now)
        }
        Some(())
    }
}

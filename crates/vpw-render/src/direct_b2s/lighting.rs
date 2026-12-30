use super::xml::Fields;
use image::{RgbaImage, imageops};
use vpw_table::backglass::Signals;

pub(super) struct Bulb {
    pub output: Option<(u16, u8)>,
    pub inverted: bool,
    pub order: u16,
    pub x: u32,
    pub y: u32,
    pub id: u16,
    pub value: u16,
    pub lit: RgbaImage,
    pub name: String,
    pub initial: bool,
}

impl Bulb {
    pub fn from_image(
        fields: Fields,
        image: RgbaImage,
        scale: f32,
        room: &mut u64,
    ) -> Option<Self> {
        let scaled = |key| (f32::from(fields.number(key)) * scale).round() as u32;
        let (w, h) = (scaled("Width"), scaled("Height"));
        if w == 0 || h == 0 || w > 2048 || h > 2048 {
            return None;
        }
        *room = room.checked_sub(u64::from(w) * u64::from(h))?;
        Some(Self {
            output: if fields.get("B2SID").parse::<u16>().is_ok() {
                None
            } else {
                fields
                    .get("RomID")
                    .parse()
                    .ok()
                    .map(|id| (fields.number("RomIDType"), id))
            },
            inverted: fields.number("RomInverted") != 0,
            order: fields.number("ZOrder"),
            x: scaled("LocX"),
            y: scaled("LocY"),
            id: fields.number("B2SID"),
            value: fields.number("B2SValue"),
            name: fields.get("Name").to_owned(),
            initial: fields.number("InitialState") != 0,
            lit: imageops::resize(&image, w, h, imageops::FilterType::Triangle),
        })
    }

    pub fn active(&self, state: &Signals) -> bool {
        if let Some(key) = self.output {
            return state
                .outputs
                .get(&key)
                .map_or(self.initial, |on| *on != self.inverted);
        }
        if self.id == 0 {
            return self.initial;
        }
        let signal = state.value(self.id);
        if self.value == 0 {
            signal != 0
        } else {
            signal == i32::from(self.value)
        }
    }
}

/// Compile the startup sequence to timed changes. Use simulation time so
/// pausing and temporarily missing a render frame do not shift the sequence.
pub(super) struct Animation {
    steps: Vec<(u64, usize, bool)>,
    duration: u64,
    loops: u64,
    end_state: u16,
}
impl Animation {
    pub fn compile(fields: &Fields, steps: &[Fields], bulbs: &[Bulb]) -> Option<Self> {
        if fields.number("StartAnimationAtBackglassStartup") == 0 {
            return None;
        }
        let interval = u64::from(fields.number("Interval").max(1));
        let mut duration = 0;
        let mut changes = vec![];
        for step in steps {
            for (key, wait, on) in [
                ("On", "WaitLoopsAfterOn", true),
                ("Off", "WaitLoopsAfterOff", false),
            ] {
                for name in step
                    .get(key)
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    for (i, _) in bulbs
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| b.name.eq_ignore_ascii_case(name))
                    {
                        changes.push((duration, i, on));
                        if changes.len() > 4096 {
                            return None;
                        }
                    }
                }
                duration += interval * u64::from(step.number(wait));
            }
        }
        (duration > 0 && !changes.is_empty()).then_some(Self {
            steps: changes,
            duration,
            loops: u64::from(fields.number("Loops")),
            end_state: fields.number("LightsStateAtAnimationEnd"),
        })
    }

    pub fn apply(&self, elapsed: u64, lit: &mut [bool]) {
        let done = self.loops != 0 && elapsed >= self.duration * self.loops;
        if done && self.end_state != 4 {
            if matches!(self.end_state, 1 | 2) {
                for &(_, i, _) in &self.steps {
                    lit[i] = self.end_state == 2;
                }
            }
            return;
        }
        if elapsed >= self.duration {
            for &(_, i, on) in &self.steps {
                lit[i] = on;
            }
        }
        if !done {
            let time = elapsed % self.duration;
            for &(_, i, on) in self.steps.iter().take_while(|s| s.0 <= time) {
                lit[i] = on;
            }
        }
    }
}

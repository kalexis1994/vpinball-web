//! Visual Pinball LightSeq queue and animation clock (parts/lightseq.cpp).
mod grid;
use crate::items::{Item, Items};
use grid::Grid;
use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
};
use vpin::vpx::{VPX, gameitem::GameItemEnum};
use vpw_vbscript::{error::Result, value::Value};

pub fn bind(
    vpx: &VPX,
    items: &Items,
    collections: &HashMap<Box<str>, Vec<Rc<Item>>>,
) -> Vec<Rc<Item>> {
    vpx.gameitems
        .iter()
        .filter_map(|part| {
            let GameItemEnum::LightSequencer(seq) = part else {
                return None;
            };
            let members = collections.get(seq.collection.to_ascii_lowercase().as_str())?;
            let item = items.get(&seq.name)?;
            item.sequence
                .set(
                    Sequencer {
                        grid: Grid::new(vpx, members, seq.pos_x, seq.pos_y),
                        interval_ms: seq.update_interval.max(1),
                        queue: VecDeque::new(),
                        next_ms: None,
                        updates: 0,
                        completions: 0,
                    }
                    .into(),
                )
                .ok()?;
            Some(item)
        })
        .collect()
}

pub(super) struct Sequencer {
    grid: Grid,
    pub interval_ms: u32,
    queue: VecDeque<Effect>,
    next_ms: Option<u64>,
    pub updates: u64,
    pub completions: u64,
}

struct Effect {
    pattern: u32,
    tail: u32,
    repeats: u32,
    pause_ms: u32,
    interval_ms: u32,
    frame: u32,
    paused: bool,
}

impl Sequencer {
    pub fn call(&mut self, name: &str, args: &[Value]) -> Result<Option<Value>> {
        match name {
            "updateinterval" => return Ok(Some(Value::Long(self.interval_ms as i32))),
            "stopplay" => {
                self.queue.clear();
                self.next_ms = None;
                self.grid.set_all(None);
            }
            "play" => {
                let arg = |index: usize| -> Result<u32> {
                    Ok(args
                        .get(index)
                        .map(Value::to_int)
                        .transpose()?
                        .unwrap_or_default()
                        .max(0) as u32)
                };
                let pattern = arg(0)?;
                if matches!(pattern, 1000 | 1001) {
                    self.grid.set_all(Some(pattern == 1001));
                } else if self.queue.len() >= 99 {
                    return Err(vpw_vbscript::error::Error::new(
                        -2147467259,
                        "Light sequence queue is full",
                    ));
                } else if matches!(pattern, 1..=8 | 29..=32 | 41..=48 | 1002 | 1003) {
                    self.queue.push_back(Effect {
                        pattern,
                        tail: arg(1)?,
                        repeats: if pattern == 1003 { 1 } else { arg(2)?.max(1) },
                        pause_ms: arg(3)?,
                        interval_ms: self.interval_ms,
                        frame: 0,
                        paused: false,
                    });
                }
            }
            _ => return Ok(None),
        }
        Ok(Some(Value::Empty))
    }

    // Return before firing PlayDone. Its handler can immediately enqueue more effects.
    pub fn advance(&mut self, now: u64) -> bool {
        let Some(effect) = self.queue.front_mut() else {
            return false;
        };
        let rate = u64::from(effect.interval_ms);
        let next = self.next_ms.get_or_insert(now + rate);
        while now >= *next {
            if effect.paused {
                effect.repeats -= 1;
                if effect.repeats == 0 {
                    self.queue.pop_front();
                    self.next_ms = None;
                    if self.queue.is_empty() {
                        self.grid.set_all(None);
                        self.completions += 1;
                        return true;
                    }
                    break;
                }
                effect.frame = 0;
                effect.paused = false;
                *next = now + rate;
                break;
            }
            self.updates += 1;
            *next += rate;
            let pause = u64::from(effect.pause_ms);
            let frame = effect.frame;
            effect.frame += 1;
            effect.paused = match effect.pattern {
                1002 if frame < 2 => {
                    self.grid.set_all(Some((frame == 0) == (effect.tail == 0)));
                    *next = now + pause;
                    false
                }
                1002 => true,
                1003 => {
                    self.grid.toggle_random(effect.tail);
                    effect.frame >= effect.pause_ms / effect.interval_ms
                }
                pattern => {
                    let duration = self.grid.duration(pattern);
                    let on = pattern % 2 == 1;
                    if frame < duration {
                        self.grid.trace(pattern, frame, on);
                    }
                    if effect.tail > 0 && frame >= effect.tail {
                        self.grid.trace(pattern, frame - effect.tail, !on);
                    }
                    effect.frame >= duration.saturating_add(effect.tail)
                }
            };
            if effect.paused {
                *next = now
                    + if effect.pattern == 1003 {
                        rate
                    } else {
                        pause.max(rate)
                    };
            }
        }
        false
    }
}
const PATTERNS: &[&str] = &[
    "up",
    "down",
    "right",
    "left",
    "diagupright",
    "diagupleft",
    "diagdownright",
    "diagdownleft",
    "middleouthoriz",
    "middleinhoriz",
    "middleoutvert",
    "middleinvert",
    "stripe1horiz",
    "stripe2horiz",
    "stripe1vert",
    "stripe2vert",
    "hatch1horiz",
    "hatch2horiz",
    "hatch1vert",
    "hatch2vert",
    "circleout",
    "circlein",
    "clockright",
    "clockleft",
    "radarright",
    "radarleft",
    "wiperright",
    "wiperleft",
    "fanleftup",
    "fanleftdown",
    "fanrightup",
    "fanrightdown",
    "arcbottomleftup",
    "arcbottomleftdown",
    "arcbottomrightup",
    "arcbottomrightdown",
    "arctopleftup",
    "arctopleftdown",
    "arctoprightup",
    "arctoprightdown",
    "screwright",
    "screwleft",
];

pub fn constant(name: &str) -> Option<i32> {
    let sequence = name.strip_prefix("seq")?;
    Some(match sequence {
        "lastdynamic" => 85,
        "alloff" => 1000,
        "allon" => 1001,
        "blinking" => 1002,
        "random" => 1003,
        _ => {
            let (pattern, offset) = if let Some(pattern) = sequence.strip_suffix("on") {
                (pattern, 1)
            } else {
                (sequence.strip_suffix("off")?, 2)
            };
            let index = PATTERNS.iter().position(|&name| name == pattern)?;
            index as i32 * 2 + offset
        }
    })
}

#[test]
fn sequencer_ids_match_the_vp_type_library() {
    assert_eq!(constant("seqrandom"), Some(1003));
    assert_eq!(constant("seqcircleouton"), Some(41));
    assert_eq!(constant("seqscrewleftoff"), Some(84));
    assert_eq!(constant("sequence"), None);
}

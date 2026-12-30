use super::scene::{Line, Position};
use super::{Error, FlexDmd, Font, Queue, Rc, Result, Scene, Value, milliseconds, number, text};

impl FlexDmd {
    fn ultra_font(&self, face: &str, brightness: i32, outline: i32) -> Result<Rc<Font>> {
        let base = if self.mode.get() == 2 {
            self.color.get()
        } else {
            0xffffff
        };
        let tint = |level: i32| {
            [0, 8, 16]
                .into_iter()
                .map(|shift| (((base >> shift) & 255) * level.clamp(0, 15) / 15) << shift)
                .sum()
        };
        self.resolve_font((
            format!("flexdmd.resources.udmd-f{face}.fnt"),
            tint(brightness),
            tint(outline),
            i32::from(outline >= 0),
        ))
        .ok_or_else(Error::invalid_call)
    }
    fn fitted_line(&self, text: String, brightness: i32, outline: i32) -> Result<Line> {
        for face in ["14by26", "12by24", "7by13"] {
            let font = self.ultra_font(face, brightness, outline)?;
            if font.measure(&text)[0] <= self.width.get() as i32 || face == "7by13" {
                return Ok(Line {
                    text,
                    font,
                    position: Position::Center,
                });
            }
        }
        Err(Error::invalid_call())
    }
    pub(super) fn static_text(&self, args: &[Value]) -> Result<Scene> {
        Ok(Scene {
            id: "text".into(),
            lines: vec![self.fitted_line(text(args, 0)?, number(args, 1)?, number(args, 2)?)?],
            timing: [14, -1, 14],
            ..Scene::default()
        })
    }
}

fn format_score(value: i32) -> String {
    let mut s = value.unsigned_abs().to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, ',')
    }
    if value < 0 {
        s.insert(0, '-')
    }
    s
}

impl Queue {
    pub(super) fn scoreboard(&mut self, d: &FlexDmd, args: &[Value]) -> Result<Scene> {
        let players = number(args, 0)?.clamp(0, 4) as usize;
        let selected = number(args, 1)? as usize;
        let h = d.height.get() as i32;
        let mut lines = Vec::with_capacity(players + 2);
        for i in 0..players {
            let highlighted = i + 1 == selected;
            let font = if highlighted {
                d.ultra_font("6by12", self.board.selected, -1)?
            } else {
                d.ultra_font("5by7", self.board.normal, -1)?
            };
            let y = if i < 2 { 1 } else { (h - 5) / 2 };
            let score = super::arg(args, i + 2)?.to_number()? as i32;
            lines.push(Line {
                text: format_score(score),
                font,
                position: Position::Corner(i % 2 == 1, y + if highlighted { 0 } else { 2 }),
            });
        }
        for i in 0..2 {
            lines.push(Line {
                text: text(args, i + 6)?,
                font: d.ultra_font("4by5", self.board.normal, -1)?,
                position: Position::Corner(i == 1, h - 6),
            });
        }
        // Tables can refresh scores every tick. Retain the background actor,
        // including its decoder and time, across those updates.
        let mut board = self
            .still
            .take()
            .filter(|s| s.id == "scoreboard")
            .unwrap_or_else(|| Scene {
                id: "scoreboard".into(),
                timing: [14, -1, 14],
                background: self.background(d, &self.board.image),
                ..Scene::default()
            });
        board.lines = lines;
        Ok(board)
    }
    pub(super) fn scene(&self, d: &FlexDmd, key: &str, args: &[Value]) -> Result<Scene> {
        let (id, background, lines, timing_index) = match key {
            "scrollingcredits" => {
                let credits = text(args, 1)?.replace('|', "\n");
                let line = Line {
                    text: credits,
                    font: d.ultra_font("4by5", number(args, 2)?, -1)?,
                    position: Position::Credits,
                };
                (String::new(), 0, vec![line], 3)
            }
            "displayscene01" => {
                let line = Line {
                    text: text(args, 2)?,
                    font: d.ultra_font("14by26", number(args, 3)?, number(args, 4)?)?,
                    position: Position::Marquee,
                };
                (text(args, 0)?, 1, vec![line], 5)
            }
            _ => {
                let identified = key == "displayscene00exwithid";
                let extended = key != "displayscene00";
                let offset = if identified { 2 } else { 0 };
                let stride = if extended { 3 } else { 2 };
                let read = |i| -> Result<_> {
                    Ok((
                        text(args, i)?,
                        number(args, i + 1)?,
                        if extended { number(args, i + 2)? } else { -1 },
                    ))
                };
                let (top, tb, to) = read(offset + 1)?;
                let (bottom, bb, bo) = read(offset + 1 + stride)?;
                let lines = match (top.is_empty(), bottom.is_empty()) {
                    (true, true) => vec![],
                    (false, true) => vec![d.fitted_line(top, tb, to)?],
                    (true, false) => vec![d.fitted_line(bottom, bb, bo)?],
                    (false, false) => vec![
                        Line {
                            text: top,
                            font: d.ultra_font("5by7", tb, to)?,
                            position: Position::Row(4),
                        },
                        Line {
                            text: bottom,
                            font: d.ultra_font("6by12", bb, bo)?,
                            position: Position::Row(15),
                        },
                    ],
                };
                (
                    if identified {
                        text(args, 0)?
                    } else {
                        String::new()
                    },
                    offset,
                    lines,
                    offset + 1 + stride * 2,
                )
            }
        };
        let i = timing_index;
        Ok(Scene {
            id,
            background: self.background(d, &text(args, background)?),
            lines,
            timing: [
                number(args, i)?,
                milliseconds(args, i + 1)?,
                number(args, i + 2)?,
            ],
            ..Scene::default()
        })
    }
}

mod layout;
mod scene;

use super::{FlexDmd, Font, arg, label_text, number, video::Playback};
use image::RgbaImage;
use scene::Scene;
use std::{collections::VecDeque, rc::Rc};
use vpw_vbscript::{Error, Object, Result, Value};

#[derive(PartialEq)]
struct Resource {
    name: String,
    stretch: i32,
    looping: bool,
    fps: u32,
}

struct Board {
    image: String,
    selected: i32,
    normal: i32,
}
impl Default for Board {
    fn default() -> Self {
        Self {
            image: String::new(),
            selected: 15,
            normal: 10,
        }
    }
}

#[derive(Default)]
pub(super) struct Queue {
    pending: VecDeque<Scene>,
    still: Option<Scene>,
    registered: Vec<Resource>,
    stretch: i32,
    board: Board,
}
impl Queue {
    pub fn draw(&mut self, canvas: &mut RgbaImage, now: u64) {
        if self
            .pending
            .front()
            .is_some_and(|s| s.finished(now, canvas.dimensions()))
        {
            self.pending.pop_front();
        }
        if let Some(scene) = self.pending.front_mut().or(self.still.as_mut()) {
            scene.draw(canvas, now);
        }
    }
    pub fn describe(&self, labels: &mut Vec<String>) -> Option<String> {
        let scene = self.pending.front().or(self.still.as_ref())?;
        labels.extend(scene.lines.iter().map(|l| l.text.clone()));
        Some(scene.id.clone())
    }
    fn background(&self, display: &FlexDmd, name: &str) -> Option<Playback> {
        if name.is_empty() {
            return None;
        }
        let resource = name
            .parse::<usize>()
            .ok()
            .and_then(|id| id.checked_sub(1))
            .and_then(|i| self.registered.get(i));
        let path = resource.map_or(name, |r| &r.name).replace(',', "|");
        let mut video = Playback::open(display, &path, resource.map_or(30, |r| r.fps))?;
        video.stretch = resource.map_or(self.stretch, |r| r.stretch).clamp(0, 3);
        video.looping = resource.is_none_or(|r| r.looping);
        Some(video)
    }
    fn register(&mut self, resource: Resource) -> Result<Value> {
        if resource.fps == 0
            && let Some(index) = self.registered.iter().position(|r| *r == resource)
        {
            return Ok(Value::Long(index as i32 + 1));
        }
        if self.registered.len() >= 4096 {
            return Err(Error::out_of_memory());
        }
        self.registered.push(resource);
        Ok(Value::Long(self.registered.len() as i32))
    }
}

struct UltraDmd(Rc<FlexDmd>);
impl FlexDmd {
    pub(crate) fn ultra_object(&self) -> Result<Value> {
        let display = self.this.upgrade().ok_or_else(Error::object_required)?;
        display.mode.set(2);
        Ok(Value::Object(Rc::new(UltraDmd(display))))
    }
}
fn text(args: &[Value], index: usize) -> Result<String> {
    label_text(arg(args, index)?)
}
fn milliseconds(args: &[Value], index: usize) -> Result<i32> {
    Ok(arg(args, index)?.to_number()?.round() as i32)
}

impl Object for UltraDmd {
    fn type_name(&self) -> &'static str {
        "UltraDMD"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let display = &self.0;
        let key = name.to_ascii_lowercase();
        let mut queue = display
            .ultra
            .try_borrow_mut()
            .map_err(|_| Error::invalid_call())?;
        match key.as_str() {
            "init" => display.running.set(true),
            "uninit" => display.running.set(false),
            "getmajorversion" => return Ok(Value::Long(1)),
            "getminorversion" | "getbuildnumber" => return Ok(Value::Long(9999)),
            "loadsetup" | "unregisterfont" => (), // No desktop registry on the web.
            "registerfont" => return Ok(Value::Long(0)),
            "setvisiblevirtualdmd" | "setflipy" => return Ok(Value::Bool(false)),
            "isrendering" => return Ok(Value::Bool(!queue.pending.is_empty())),
            "cancelrendering" => queue.pending.clear(),
            "cancelrenderingwithid" => {
                let id = text(args, 0)?;
                queue.pending.retain(|s| s.id != id);
            }
            "clear" | "displayversioninfo" => {
                queue.still = None;
                display.surface.borrow_mut().fill(0);
            }
            "setprojectfolder" => {
                display.set("ProjectFolder", &[], arg(args, 0)?.clone(), false)?
            }
            "setvideostretchmode" => queue.stretch = number(args, 0)?,
            "setscoreboardbackgroundimage" => {
                let board = Board {
                    image: text(args, 0)?,
                    selected: number(args, 1)?,
                    normal: number(args, 2)?,
                };
                if board.image != queue.board.image
                    && queue.still.as_ref().is_some_and(|s| s.id == "scoreboard")
                {
                    let background = queue.background(display, &board.image);
                    if let Some(scene) = &mut queue.still {
                        scene.background = background;
                    }
                }
                queue.board = board;
            }
            "createanimationfromimages" | "registervideo" => {
                let video = key == "registervideo";
                let parameter = number(args, 0)?;
                return queue.register(Resource {
                    name: text(args, 2)?,
                    looping: arg(args, 1)?.to_bool()?,
                    stretch: if video { parameter } else { 0 },
                    fps: if video {
                        0
                    } else {
                        parameter.clamp(1, 240) as u32
                    },
                });
            }
            "displayscoreboard" | "displayscoreboard00" | "displaytext" => {
                if queue.pending.is_empty() {
                    queue.still = Some(if key == "displaytext" {
                        display.static_text(args)?
                    } else {
                        queue.scoreboard(display, args)?
                    });
                }
            }
            "modifyscene00" | "modifyscene00ex" => {
                let id = text(args, 0)?;
                if let Some(scene) = queue
                    .pending
                    .front_mut()
                    .filter(|s| !id.is_empty() && s.id == id && s.start.is_some())
                {
                    for (i, line) in scene.lines.iter_mut().take(2).enumerate() {
                        line.text = text(args, i + 1)?;
                    }
                    if key == "modifyscene00ex" {
                        scene.timing[1] =
                            (scene.elapsed as i32).saturating_add(milliseconds(args, 3)?);
                    }
                }
            }
            "displayscene00"
            | "displayscene00ex"
            | "displayscene00exwithid"
            | "displayscene01"
            | "scrollingcredits" => {
                if queue.pending.len() >= 1024 {
                    return Err(Error::out_of_memory());
                }
                let scene = queue.scene(display, &key, args)?;
                if key == "displayscene00exwithid"
                    && arg(args, 1)?.to_bool()?
                    && !scene.id.is_empty()
                    && queue
                        .pending
                        .front()
                        .is_some_and(|s| s.id == scene.id && s.start.is_some())
                {
                    queue.pending.retain(|s| s.id != scene.id);
                }
                queue.still = None;
                queue.pending.push_back(scene);
            }
            _ => return Err(Error::no_such_member(name)),
        }
        Ok(Value::Empty)
    }
}

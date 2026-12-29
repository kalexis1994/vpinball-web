//! PinUp Player script interface. Display time follows the simulation, including pause.
mod label;
mod media;
pub use label::Label;
use media::Media;
use std::{
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
};
use vpw_vbscript::{
    error::{Error, Result},
    object::Object,
    value::Value,
};

#[derive(Default)]
pub struct PinDisplay {
    now: Cell<u64>,
    screens: RefCell<HashMap<i32, Screen>>,
    pub media: RefCell<Media>,
}

#[derive(Default)]
pub struct Screen {
    pub page: i32,
    default_page: i32,
    expiry: Option<u64>,
    pub labels: Vec<Label>,
}

impl Screen {
    fn show(&mut self, page: i32, duration: u64, now: u64, clear: bool) {
        for label in &mut self.labels {
            label.animation = None;
            if self.page != page && label.page == page {
                if clear {
                    label.text.clear();
                }
                if page > 1 {
                    label.visible = label.initial_visible;
                }
            }
        }
        if self.page == page {
            if let Some(end) = &mut self.expiry {
                *end += duration;
            }
            return;
        }
        self.page = page;
        self.expiry = (duration > 0).then_some(now + duration);
        if duration == 0 && page >= 0 {
            self.default_page = page;
        }
    }
}

impl PinDisplay {
    pub fn advance(&self, now: u64) {
        self.now.set(now);
        for screen in self.screens.borrow_mut().values_mut() {
            if screen.expiry.is_some_and(|end| now >= end) {
                screen.expiry = None;
                screen.show(screen.default_page, 0, now, false);
            }
        }
    }

    pub fn screen(&self, id: i32) -> Option<Ref<'_, Screen>> {
        Ref::filter_map(self.screens.borrow(), |screens| screens.get(&id)).ok()
    }

    pub fn now_ms(&self) -> u64 {
        self.now.get()
    }
}

impl Object for PinDisplay {
    fn type_name(&self) -> &'static str {
        "PinDisplay"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let command = name.to_ascii_lowercase();
        let arg = |i: usize| args.get(i).unwrap_or(&Value::Empty);
        let string = |i| arg(i).to_str().map(|s| s.to_string());
        let now = self.now.get();
        match command.as_str() {
            "getroot" => return Ok(Value::str("")),
            "labelinit" | "labelnew" | "labelset" | "labelshowpage" | "setscreenex" => {
                let mut screens = self.screens.borrow_mut();
                let screen = screens.entry(arg(0).to_int()?).or_default();
                match command.as_str() {
                    "labelnew" => {
                        let name = string(1)?;
                        if !screen
                            .labels
                            .iter()
                            .any(|l| l.name.eq_ignore_ascii_case(&name))
                        {
                            let visible = arg(11).to_bool()?;
                            screen.labels.push(Label {
                                name,
                                text: String::new(),
                                image: None,
                                image_percent: [100., 100.],
                                interval_ms: 40,
                                visible,
                                initial_visible: visible,
                                size: arg(3).to_number()? as f32,
                                color: arg(4).to_int()? as u32,
                                align: [arg(6).to_int()?, arg(7).to_int()?],
                                position: [arg(8).to_number()? as f32, arg(9).to_number()? as f32],
                                page: arg(10).to_int()?,
                                animation: None,
                            });
                        }
                    }
                    "labelset" => {
                        let name = string(1)?;
                        if let Some(label) = screen
                            .labels
                            .iter_mut()
                            .find(|l| l.name.eq_ignore_ascii_case(&name))
                        {
                            label.set(string(2)?, arg(3).to_bool()?, &string(4)?, screen.page, now);
                        }
                    }
                    "labelshowpage" => {
                        let duration = arg(2).to_number()?.max(0.);
                        let ms = if duration >= 501. {
                            duration
                        } else {
                            duration * 1000.
                        };
                        screen.show(
                            arg(1).to_int()?,
                            ms.min(u32::MAX as f64) as u64,
                            now,
                            string(3)? == "clear",
                        );
                    }
                    _ => {}
                }
            }
            "b2sinit" => self.media.borrow_mut().pack = string(1)?.to_ascii_lowercase(),
            "b2sdata" if arg(1).to_int()? != 0 => self.media.borrow_mut().trigger(&string(0)?),
            "b2sdata" => {}
            "playlistplayex" if arg(0).to_int()? == 1 => self.media.borrow_mut().play(
                format!("{}/{}", string(1)?, string(2)?),
                arg(3).to_int()?,
                arg(4).to_int()?,
            ),
            "setvolumecurrent" if arg(0).to_int()? == 1 => {
                self.media.borrow_mut().set_current_volume(arg(1).to_int()?)
            }
            "playstop" if arg(0).to_int()? == 1 => self.media.borrow_mut().stop(),
            "setbackground" if arg(0).to_int()? == 1 => {
                self.media.borrow_mut().background_mode = arg(1).to_bool()?
            }
            "sendmsg" => self.media.borrow_mut().message(&string(0)?),
            "playlistplayex" | "playstop" | "setbackground" | "setvolumecurrent" => {}
            _ => return Err(Error::no_such_member(name)),
        }
        Ok(Value::Empty)
    }
}

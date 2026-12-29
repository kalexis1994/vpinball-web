//! Resolve PinUp triggers on the FullDMD channel. The platform only decodes local files.
use std::collections::HashMap;

#[derive(Clone, Default)]
struct Clip {
    path: String,
    priority: i32,
    volume: i32,
    mode: String,
    length_ms: u32,
    hide_labels: bool,
}

#[derive(Default)]
pub struct Media {
    pub pack: String,
    pub background_mode: bool,
    hide_next: bool,
    triggers: HashMap<String, Vec<Clip>>,
    pending: Vec<String>,
    configured: bool,
    background: Option<Clip>,
    current: Option<Clip>,
    pub generation: u32,
    pub frames: u64,
    pub image_frames: u64,
    pub ready: bool,
}

fn columns(row: &str) -> Vec<String> {
    let mut quoted = false;
    let mut value = String::new();
    let mut fields = Vec::new();
    for ch in row.chars() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut value)),
            _ => value.push(ch),
        }
    }
    fields.push(value);
    fields
}

impl Media {
    pub fn configure(&mut self, csv: &str) {
        self.triggers.clear();
        for row in csv.lines().filter(|l| !l.trim().is_empty()) {
            let fields = columns(row.trim());
            if fields.len() < 13 || fields[1] != "1" || fields[4] != "1" {
                continue;
            }
            self.triggers
                .entry(fields[3].to_ascii_lowercase())
                .or_default()
                .push(Clip {
                    path: format!("{}/{}", fields[5], fields[6]).to_ascii_lowercase(),
                    volume: fields[7].parse().unwrap_or(100),
                    priority: fields[8].parse().unwrap_or(0),
                    length_ms: (fields[9].parse::<f32>().unwrap_or(0.) * 1000.) as u32,
                    mode: fields[12].to_ascii_lowercase(),
                    hide_labels: false,
                });
        }
        self.configured = true;
        for key in std::mem::take(&mut self.pending) {
            self.trigger(&key);
        }
    }

    pub fn trigger(&mut self, key: &str) {
        if !self.configured && self.pending.len() < 128 {
            self.pending.push(key.into());
            return;
        }
        if let Some(clips) = self.triggers.get(&key.to_ascii_lowercase()).cloned() {
            for clip in clips {
                self.select(clip);
            }
        }
    }

    pub fn play(&mut self, path: String, volume: i32, priority: i32) {
        self.select(Clip {
            path: path.to_ascii_lowercase(),
            volume,
            priority,
            mode: if self.background_mode {
                "setbg"
            } else {
                "normal"
            }
            .into(),
            ..Default::default()
        });
    }

    pub fn message(&mut self, json: &str) {
        if let Ok(msg) = serde_json::from_str::<serde_json::Value>(json)
            && msg["mt"] == 301
            && msg["SN"] == 1
            && msg["FN"] == 34
        {
            self.hide_next = true;
        }
    }

    fn select(&mut self, mut clip: Clip) {
        match clip.mode.as_str() {
            "stopplayer" => self.stop(),
            "stopfile" => {
                if self
                    .background
                    .as_ref()
                    .is_some_and(|c| c.path == clip.path)
                {
                    self.background = None;
                }
                if self.current.as_ref().is_some_and(|c| c.path == clip.path) {
                    self.stop();
                }
            }
            "setbg" => {
                self.background = Some(clip);
                if self.current.as_ref().is_none_or(|c| c.mode == "setbg") {
                    self.stop();
                }
            }
            _ => {
                if self
                    .current
                    .as_ref()
                    .is_some_and(|c| c.mode != "setbg" && c.priority > clip.priority)
                {
                    return;
                }
                clip.hide_labels = std::mem::take(&mut self.hide_next);
                self.replace(Some(clip));
            }
        }
    }

    fn replace(&mut self, clip: Option<Clip>) {
        self.current = clip;
        self.ready = false;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn stop(&mut self) {
        self.replace(self.background.clone());
    }
    pub fn finished(&mut self, generation: u32) {
        if generation != self.generation {
            return;
        }
        if self.current.as_ref().is_some_and(|c| c.mode == "setbg") {
            self.background = None;
        }
        self.stop();
    }
    pub fn hide_labels(&self) -> bool {
        self.ready && self.current.as_ref().is_some_and(|c| c.hide_labels)
    }
    pub fn descriptor(&self) -> serde_json::Value {
        self.current.as_ref().map_or(serde_json::Value::Null, |c| {
            serde_json::json!({
                "generation":self.generation,"path":c.path,"volume":c.volume.clamp(0,100),
                "loop":matches!(c.mode.as_str(),"loop"|"setbg"),"lengthMs":c.length_ms,
            })
        })
    }
}

//! Resolve PinUp triggers on the FullDMD channel. The platform only decodes local files.
mod panels;
mod score_overlay;
use std::collections::{BTreeMap, HashMap};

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
    score_layout: score_overlay::Layout,
    aperture: Option<[f32; 4]>,
    pub panels: BTreeMap<u32, panels::Panel>,
    pub pack: String,
    pub background_mode: bool,
    hide_next: bool,
    playlist_volumes: HashMap<String, i32>,
    screen_volume: Option<i32>,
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
    pub fn channel(&mut self, id: u32) -> Option<&mut Media> {
        if id == 1 {
            Some(self)
        } else {
            self.panels.get_mut(&id).map(|p| &mut p.channel)
        }
    }
    /// PUPScreen::ResolveVolume and EffectiveVolume. The screen multiplier
    /// applies after the per-item clamp, so 150% on a 50% screen gives 75%.
    fn effective_volume(&self, clip: &Clip) -> i32 {
        let playlist = clip.path.split('/').next().unwrap_or_default();
        let raw = if clip.volume == -1 {
            self.playlist_volumes.get(playlist).copied().unwrap_or(100)
        } else {
            clip.volume
        };
        let scaled = i64::from(raw.clamp(1, 200)) * i64::from(self.screen_volume.unwrap_or(100));
        ((scaled + 50) / 100).clamp(1, 100) as i32
    }

    pub fn configure_volume(&mut self, playlists: &str, screens: &str) {
        self.panels = panels::parse(screens);
        self.playlist_volumes = playlists
            .lines()
            .filter_map(|row| {
                let fields = columns(row.trim());
                let key = fields.get(1)?.to_ascii_lowercase();
                let volume = fields.get(5)?.parse::<i32>().ok()?;
                Some((key, volume))
            })
            .collect();
        for panel in self.panels.values_mut() {
            panel
                .channel
                .playlist_volumes
                .clone_from(&self.playlist_volumes);
        }
        self.screen_volume = screens.lines().find_map(|row| {
            let fields = columns(row.trim());
            if fields.first()?.trim() != "1" {
                return None;
            }
            fields.get(6)?.trim().parse::<i32>().ok().filter(|v| *v > 0)
        });
    }

    pub fn set_current_volume(&mut self, volume: i32) {
        if let Some(clip) = self.current.as_mut() {
            clip.volume = volume.clamp(1, 200);
        }
    }

    pub fn configure(&mut self, csv: &str) {
        self.triggers.clear();
        for panel in self.panels.values_mut() {
            panel.channel.triggers.clear();
        }
        for row in csv.lines().filter(|l| !l.trim().is_empty()) {
            let fields = columns(row.trim());
            if fields.len() < 13 || fields[1] != "1" {
                continue;
            }
            let Ok(id) = fields[4].parse::<u32>() else {
                continue;
            };
            let triggers = if id == 1 {
                &mut self.triggers
            } else if let Some(panel) = self.panels.get_mut(&id) {
                &mut panel.channel.triggers
            } else {
                continue;
            };
            triggers
                .entry(fields[3].to_ascii_lowercase())
                .or_default()
                .push(Clip {
                    path: format!("{}/{}", fields[5], fields[6]).to_ascii_lowercase(),
                    volume: fields[7]
                        .trim()
                        .parse::<f32>()
                        .map_or(-1, |v| v.round() as i32),
                    priority: fields[8].parse().unwrap_or(0),
                    length_ms: (fields[9].parse::<f32>().unwrap_or(0.) * 1000.) as u32,
                    mode: fields[12].to_ascii_lowercase(),
                    hide_labels: false,
                });
        }
        self.configured = true;
        for panel in self.panels.values_mut() {
            panel.channel.trigger("D0");
        }
        for key in std::mem::take(&mut self.pending) {
            self.trigger(&key);
        }
    }

    pub fn trigger(&mut self, key: &str) {
        if !self.configured && self.pending.len() < 128 {
            self.pending.push(key.into());
            return;
        }
        for panel in self.panels.values_mut() {
            panel.channel.trigger(key);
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
        if !matches!(clip.mode.as_str(), "stopfile" | "stopplayer") {
            if clip.priority == 999 {
                self.stop();
                return;
            }
            if let Some(current) = self.current.as_mut() {
                if current.mode != "setbg" && current.priority > clip.priority {
                    return;
                }
                // PinUp updates the volume of a repeated file without restarting its decoder.
                if current.path == clip.path {
                    if clip.mode == "setbg" {
                        self.background = Some(clip.clone());
                    }
                    if current.mode != "setbg" || clip.mode == "setbg" {
                        current.volume = clip.volume;
                    }
                    return;
                }
            }
        }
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
                self.stop();
            }
            _ => {
                clip.hide_labels = std::mem::take(&mut self.hide_next);
                self.replace(Some(clip));
            }
        }
    }

    fn replace(&mut self, clip: Option<Clip>) {
        self.aperture = None;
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
                "generation":self.generation,"path":c.path,"volume":self.effective_volume(c),
                "loop":matches!(c.mode.as_str(),"loop"|"setbg"),"lengthMs":c.length_ms,
            })
        })
    }
}

//! PinUp LabelSet special commands and percentage-based FullDMD layout.
pub struct Label {
    pub name: String,
    pub text: String,
    pub image: Option<String>,
    pub image_percent: [f32; 2],
    pub interval_ms: u32,
    pub visible: bool,
    pub(super) initial_visible: bool,
    pub size: f32,
    pub color: u32,
    pub align: [i32; 2],
    pub position: [f32; 2],
    pub page: i32,
    pub(super) animation: Option<Animation>,
}

pub(super) struct Animation {
    start: u64,
    duration: u64,
    period: u64,
    motion: u64,
    from: [f32; 2],
    to: [f32; 2],
    color: u32,
}

impl Label {
    pub(super) fn set(&mut self, text: String, visible: bool, special: &str, page: i32, now: u64) {
        let unchanged = text == "`u`";
        if !unchanged {
            let path = text.trim().replace('\\', "/").to_ascii_lowercase();
            if path.ends_with(".gif") || path.ends_with(".png") || path.ends_with(".jpg") {
                self.image = Some(path.trim_start_matches('/').to_owned());
            }
            self.text = text;
        }
        if self
            .animation
            .as_ref()
            .is_some_and(|a| now - a.start >= a.duration)
        {
            self.animation = None;
        }
        if (unchanged || page == self.page) && self.animation.is_none() {
            self.visible = visible;
        }
        if special.is_empty() {
            return;
        }
        // PuP accepts loose numeric properties, including 100., single quotes,
        // trailing commas and occasionally a missing opening quote.
        let mut options = serde_json::json!({});
        for pair in special.trim().trim_matches(['{', '}']).split(',') {
            if let Some((key, value)) = pair.split_once(':') {
                let key = key.trim().trim_matches(['\'', '"']);
                let value = value.trim().trim_matches(['\'', '"']);
                if let Ok(n) = value.parse::<i64>() {
                    options[key] = n.into();
                } else if let Ok(n) = value.parse::<f64>() {
                    options[key] = n.into();
                }
            }
        }
        let number = |key: &str| options[key].as_f64().unwrap_or(0.) as f32;
        match options["mt"].as_i64() {
            Some(2) => {
                for (i, key) in ["width", "height"].iter().enumerate() {
                    if options[key].is_number() {
                        self.image_percent[i] = number(key).clamp(0., 100.);
                    }
                }
                if let Some(speed) = options["anigif"].as_u64() {
                    self.interval_ms = if speed >= 100 {
                        40
                    } else {
                        330 - speed as u32 * 3
                    };
                }
                for (index, axis) in ["x", "y"].iter().enumerate() {
                    if let Some(n) = options[format!("{axis}align")].as_i64() {
                        self.align[index] = n as i32;
                    }
                    if let Some(n) = options[format!("{axis}pos")].as_f64() {
                        self.position[index] = n as f32;
                    }
                }
                if let Some(n) = options["color"].as_i64() {
                    self.color = n as u32;
                }
                if let Some(n) = options["pagenum"].as_i64() {
                    self.page = n as i32;
                }
            }
            Some(1) if matches!(options["at"].as_i64(), Some(1 | 2)) => {
                let duration = number("len") as u64;
                let motion = number("mlen") as u64;
                self.animation = Some(Animation {
                    start: now,
                    duration,
                    period: number("fq") as u64,
                    motion: if motion == 0 { duration } else { motion },
                    from: [number("xps"), number("yps")],
                    to: [number("xpe"), number("ype")],
                    color: options["fc"].as_i64().map_or(self.color, |n| n as u32),
                });
            }
            _ => {}
        }
    }

    /// Top-left origin and COLORREF for the current frame, in panel units.
    pub fn layout(
        &self,
        page: i32,
        now: u64,
        size: [f32; 2],
        extent: [f32; 2],
    ) -> Option<([f32; 2], u32)> {
        if (self.page >= 0 && page != self.page) || self.text.trim().is_empty() {
            return None;
        }
        let animation = self
            .animation
            .as_ref()
            .filter(|a| now - a.start < a.duration);
        if let Some(a) = animation {
            if a.period > 0 && ((now - a.start) / a.period).is_multiple_of(2) {
                return None;
            }
        } else if !self.visible {
            return None;
        }
        let origin = std::array::from_fn(|i| {
            let align = self.align[i].clamp(0, 2) as f32 * 0.5;
            let anchor = if self.position[i] == 0. {
                align
            } else {
                self.position[i] * 0.01
            };
            let base = anchor * size[i] - align * extent[i];
            let Some(a) = animation else { return base };
            let endpoint = |v: f32| match v {
                -1. => -extent[i],
                0. => base,
                1. => size[i],
                _ => v * 0.01 * size[i],
            };
            let progress = ((now - a.start) as f32 / a.motion.max(1) as f32).min(1.);
            endpoint(a.from[i]) * (1. - progress) + endpoint(a.to[i]) * progress
        });
        Some((origin, animation.map_or(self.color, |a| a.color)))
    }
}

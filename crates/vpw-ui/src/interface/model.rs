//! Data supplied by a platform library. No archive bodies cross this boundary.
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Firmware {
    pub status: String,
    pub name: Option<String>,
    pub zip: Option<String>,
    pub embedded: bool,
}

#[derive(Deserialize)]
pub struct Machine {
    pub name: String,
    pub manufacturer: String,
    pub year: u16,
    pub players: u8,
    pub designers: Vec<String>,
}

impl Machine {
    pub fn origin(&self) -> String {
        match self.year {
            0 => self.manufacturer.clone(),
            year => format!("{} {year}", self.manufacturer).trim().to_owned(),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Table {
    pub machine: Option<Machine>,
    pub id: String,
    pub table_name: Option<String>,
    pub file_name: String,
    pub file_size: u64,
    pub author: Option<String>,
    pub version: Option<String>,
    pub rom: Firmware,
    pub thumb_mime: Option<String>,
}
impl Table {
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.machine.as_ref().is_some_and(|machine| {
                machine.name.to_lowercase().contains(query)
                    || machine.manufacturer.to_lowercase().contains(query)
                    || machine.year.to_string().contains(query)
                    || machine
                        .designers
                        .iter()
                        .any(|designer| designer.to_lowercase().contains(query))
            })
            || [
                Some(self.title()),
                Some(&self.file_name),
                self.author.as_deref(),
                self.rom.name.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|s| s.to_lowercase().contains(query))
    }
    pub fn title(&self) -> &str {
        self.table_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                self.file_name
                    .rsplit_once('.')
                    .filter(|(_, extension)| {
                        extension.eq_ignore_ascii_case("vpx")
                            || extension.eq_ignore_ascii_case("vpb")
                            || extension.eq_ignore_ascii_case("vpw")
                    })
                    .map_or(&self.file_name, |(stem, _)| stem)
            })
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Catalog {
    pub packs: Vec<String>,
    pub tables: Vec<Table>,
    pub roms: Vec<String>,
    pub wpc: Vec<String>,
    pub usage: u64,
    pub quota: u64,
    pub unavailable: bool,
    pub loose_only: bool,
    pub bundles_only: bool,
}

impl Catalog {
    pub fn status(&self, rom: &Firmware, matched: Option<bool>) -> (String, bool) {
        if rom.status == "none" {
            return ("No ROM".into(), true);
        }
        let Some(name) = &rom.name else {
            return ("ROM name unknown".into(), false);
        };
        let set = name.to_ascii_lowercase();
        let ready = rom.embedded || matched.unwrap_or_else(|| self.roms.contains(&set));
        let mut text = format!(
            "ROM {} · {}",
            rom.zip.as_deref().unwrap_or(name),
            if ready { "available" } else { "missing" }
        );
        if rom.embedded {
            text.push_str(" · embedded");
        }
        let supported = ["t2_l8", "taf_l7", "tz_94h", "tom_13", "afm_113b", "mm_109b"];
        if set == "tom_14hb" {
            text.push_str(" · U22 error. Add tom_13.zip for arcade play.");
            return (text, false);
        }
        if self.wpc.contains(&set) && !supported.contains(&set.as_str()) {
            text.push_str(" · WPC unsupported");
            return (text, false);
        }
        (text, ready)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Review {
    pub backglasses: Vec<Incoming>,
    pub packs: Vec<Incoming>,
    pub tables: Vec<Incoming>,
    pub roms: Vec<Incoming>,
    pub adopted: Vec<(String, String)>,
    pub alternates: Vec<(String, String, String)>,
    pub errors: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Incoming {
    pub layouts: Vec<String>,
    pub selected: usize,
    pub name: String,
    pub size: u64,
    pub origin: String,
    pub replaces: bool,
    pub error: Option<String>,
    pub rom: Option<Firmware>,
    pub waiting: bool,
    pub unclaimed: bool,
}

#[derive(Default)]
pub struct Model {
    pub(super) account: super::account::Account,
    pub(super) standings: std::collections::HashMap<String, super::gallery::CardStanding>,
    pub online: bool,
    pub catalog: Catalog,
    pub review: Option<Review>,
    pub settings: Value,
    /// A device restriction, kept separate from the user's saved preference.
    pub occlusion_unavailable: bool,
    pub progress: String,
    pub errors: Vec<String>,
    pub search: String,
    pub title: String,
    pub stats: Value,
    pub backglass_aspect: Option<f32>,
    pub integrated_score: bool,
    /// Normalized aperture for a scripted display in a generated backglass.
    pub score_window: Option<[f32; 4]>,
    /// Normalized DMD opening in the composed PuP backglass and optional topper.
    pub pup_score_window: Option<[f32; 4]>,
    pub notice: String,
    pub monitor: crate::telemetry::MonitorMode,
    pub benchmark_requested: bool,
    pub benchmark: Option<[String; 2]>,
    pub fullscreen: Option<bool>,
    pub frame_history: crate::telemetry::FrameHistory,
    pub update: bool,
    pub touch: bool,
    pub held: Vec<String>,
    pub pull: f32,
}

pub fn bytes(n: u64) -> String {
    let mut amount = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if amount < 1024.0 {
            return format!("{amount:.1} {unit}");
        }
        amount /= 1024.;
    }
    format!("{amount:.1} PB")
}

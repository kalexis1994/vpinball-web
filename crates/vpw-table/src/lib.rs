//! Read VPX tables, VPW packages and VPB bundles for the menu and game.
//!
//! Parsing the container (OLE Compound File + BIFF records) is done by the
//! [`vpin`] crate, so all we do here is build the summary the UI consumes.

pub mod animation;
pub mod backbox;
pub mod backdrop;
pub mod backglass;
pub mod ball;
pub mod builtin;
pub mod controls;
pub mod dragpoint;
pub mod flasher;
pub mod flipper;
pub mod geometry;
pub mod launcher;
pub mod light;
pub mod meshes;
pub mod physics;
mod profile;
pub use profile::{
    ParsedTable, parse_for_play, physics_profile, read_for_play, read_path_with_profile,
    read_with_profile,
};
pub mod plunger;
pub mod ramp;
pub mod rom;
pub mod rubber;
pub mod sound;
mod source;
pub use source::{EmbeddedRom, embedded_backglass};
pub mod surface;
pub mod triangulate;
pub mod trigger;

pub use geometry::{Scene, extract};

pub use rom::RomRequirement;

/// Everything the menu needs to know about a table without fully loading it.
#[derive(Debug, Clone)]
pub struct TableSummary {
    pub table_name: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub release_date: Option<String>,
    pub description: Option<String>,
    /// Screenshot embedded in the `.vpx`, if the table ships one. Works as a
    /// thumbnail.
    pub screenshot: Option<Vec<u8>>,
    pub rom: RomRequirement,
    pub rom_embedded: bool,
    /// File format version (e.g. 1080 = VPX 10.8).
    pub file_version: u32,
    pub gameitem_count: usize,
    pub image_count: usize,
    pub sound_count: usize,
    /// Length of the VBScript in bytes. Useful as a complexity signal.
    pub script_len: usize,
    /// The script's media project can exist even on a ROM-free table.
    pub media_key: Option<String>,
    pub reviewed_edition: Option<String>,
}

#[derive(Debug)]
pub struct ReadError(String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "could not read the table: {}", self.0)
    }
}

impl std::error::Error for ReadError {}

/// Summarize a VPX or VPW in memory. The script remains authoritative for ROM detection.
pub fn summarize(bytes: &[u8]) -> Result<TableSummary, ReadError> {
    let input = source::TableInput::from_bytes(bytes).map_err(|e| ReadError(e.to_string()))?;
    let vpx = vpin::vpx::from_bytes(&input.bytes).map_err(|e| ReadError(e.to_string()))?;

    let script = vpx.gamedata.code.string.as_str();
    let info = vpx.info;

    Ok(TableSummary {
        table_name: non_empty(info.table_name),
        author: non_empty(info.author_name),
        version: non_empty(info.table_version),
        release_date: non_empty(info.release_date),
        description: non_empty(info.table_description),
        screenshot: info.screenshot.filter(|s| !s.is_empty()),
        rom: input
            .requirement(script)
            .map_err(|e| ReadError(e.to_string()))?,
        rom_embedded: input.rom.is_some(),
        file_version: vpx.version.u32(),
        gameitem_count: vpx.gameitems.len(),
        image_count: vpx.images.len(),
        sound_count: vpx.sounds.len(),
        script_len: script.len(),
        media_key: rom::media_key(script),
        reviewed_edition: launcher::catalog::reviewed_digest(&input.bytes),
    })
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

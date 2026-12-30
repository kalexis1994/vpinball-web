//! Bridge to JS for reading tables and bundles from the menu.
//!
//! This crate is the app's only wasm<->JS boundary, so the bindings for the
//! table library live here even though the logic is in `vpw-table`.

use vpw_table::RomRequirement;
use wasm_bindgen::prelude::*;

/// Summary of a table, exactly as the menu consumes it.
#[wasm_bindgen]
pub struct TableInfo {
    inner: vpw_table::TableSummary,
    launcher: Option<vpw_table::launcher::Card>,
}

#[wasm_bindgen]
impl TableInfo {
    #[wasm_bindgen(getter, js_name = reviewedEdition)]
    pub fn reviewed_edition(&self) -> Option<String> {
        self.inner.reviewed_edition.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn machine(&self) -> Option<String> {
        serde_json::to_string(&self.launcher.as_ref()?.machine).ok()
    }

    #[wasm_bindgen(getter)]
    pub fn preview(&mut self) -> Option<Vec<u8>> {
        self.launcher.as_mut()?.photo.take()
    }

    #[wasm_bindgen(getter, js_name = tableName)]
    pub fn table_name(&self) -> Option<String> {
        self.inner.table_name.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn author(&self) -> Option<String> {
        self.inner.author.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn version(&self) -> Option<String> {
        self.inner.version.clone()
    }

    #[wasm_bindgen(getter, js_name = releaseDate)]
    pub fn release_date(&self) -> Option<String> {
        self.inner.release_date.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn description(&self) -> Option<String> {
        self.inner.description.clone()
    }

    /// Version of the VPX format, e.g. 1080 for VPX 10.8.
    #[wasm_bindgen(getter, js_name = fileVersion)]
    pub fn file_version(&self) -> u32 {
        self.inner.file_version
    }

    #[wasm_bindgen(getter, js_name = gameitemCount)]
    pub fn gameitem_count(&self) -> usize {
        self.inner.gameitem_count
    }

    #[wasm_bindgen(getter, js_name = imageCount)]
    pub fn image_count(&self) -> usize {
        self.inner.image_count
    }

    #[wasm_bindgen(getter, js_name = soundCount)]
    pub fn sound_count(&self) -> usize {
        self.inner.sound_count
    }

    #[wasm_bindgen(getter, js_name = scriptLen)]
    pub fn script_len(&self) -> usize {
        self.inner.script_len
    }

    #[wasm_bindgen(getter, js_name = mediaKey)]
    pub fn media_key(&self) -> Option<String> {
        self.inner.media_key.clone()
    }

    /// `"none"` | `"required"` | `"unknown"`.
    ///
    /// `"unknown"` means the table uses VPinMAME but builds the ROM name at
    /// runtime, so we have to ask the user for it.
    #[wasm_bindgen(getter, js_name = romStatus)]
    pub fn rom_status(&self) -> String {
        match self.inner.rom {
            RomRequirement::NotNeeded => "none",
            RomRequirement::Required { .. } => "required",
            RomRequirement::RequiredUnknown => "unknown",
        }
        .to_string()
    }

    #[wasm_bindgen(getter, js_name = romEmbedded)]
    pub fn rom_embedded(&self) -> bool {
        self.inner.rom_embedded
    }

    /// Name of the PinMAME set, e.g. `f14_l1`.
    #[wasm_bindgen(getter, js_name = romName)]
    pub fn rom_name(&self) -> Option<String> {
        match &self.inner.rom {
            RomRequirement::Required { game_name, .. } => Some(game_name.clone()),
            _ => None,
        }
    }

    /// The file that has to be obtained, e.g. `f14_l1.zip`.
    #[wasm_bindgen(getter, js_name = romZip)]
    pub fn rom_zip(&self) -> Option<String> {
        self.inner.rom.zip_file_name()
    }

    /// Other ROM versions the script mentions.
    #[wasm_bindgen(getter, js_name = romAlternates)]
    pub fn rom_alternates(&self) -> Vec<String> {
        match &self.inner.rom {
            RomRequirement::Required { alternates, .. } => alternates.clone(),
            _ => Vec::new(),
        }
    }

    /// Screenshot embedded in the `.vpx`, if it carries one. Raw image bytes.
    #[wasm_bindgen(getter)]
    pub fn screenshot(&self) -> Option<Vec<u8>> {
        self.inner.screenshot.clone()
    }
}

/// Validate a paged VPB firmware set against the same script rules as native loading.
#[wasm_bindgen(js_name = readTable)]
pub fn read_table(bytes: &[u8], scoped_set: Option<String>) -> Result<TableInfo, JsError> {
    let mut inner = vpw_table::summarize(bytes).map_err(|e| JsError::new(&e.to_string()))?;
    if let Some(set) = scoped_set {
        inner.rom = inner.rom.with_embedded_set(&set)?;
        inner.rom_embedded = true;
    }
    Ok(TableInfo {
        inner,
        launcher: vpw_table::launcher::read(bytes),
    })
}

/// Static catalog photo. No script, ROM, player or graphics device is started.
#[wasm_bindgen(js_name = renderPreview)]
pub fn render_preview(bytes: &[u8]) -> Result<Vec<u8>, JsError> {
    if let Some(photo) = vpw_table::launcher::read(bytes).and_then(|card| card.photo) {
        return Ok(photo);
    }
    let (table, mut scene, _) = vpw_table::ParsedTable::from_bytes(bytes)?.into_player_scene();
    drop(table);
    if let Some(xml) = vpw_table::embedded_backglass(bytes)? {
        vpw_render::direct_b2s::Backglass::bind(&mut scene, Some(&xml), false);
    }
    Ok(vpw_render::preview::render(&scene)?)
}

/// Only the checked-in digest catalog can request an edition's local artwork.
#[wasm_bindgen(js_name = cabinetDonor)]
pub fn cabinet_donor(hash: &str) -> Option<String> {
    vpw_table::launcher::catalog::donor(hash).map(str::to_owned)
}

#[wasm_bindgen(js_name = cabinetFiles)]
pub fn cabinet_files(hash: &str, donor: &[u8]) -> Result<js_sys::Array, JsError> {
    let files = vpw_table::launcher::catalog::export(hash, (!donor.is_empty()).then_some(donor))?;
    let output = js_sys::Array::new();
    for (name, data) in files {
        let item = js_sys::Array::new();
        item.push(&JsValue::from_str(&name));
        item.push(&js_sys::Uint8Array::from(data.as_slice()));
        output.push(&item);
    }
    Ok(output)
}

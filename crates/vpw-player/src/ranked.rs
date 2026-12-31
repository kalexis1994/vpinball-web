//! Cold-start ranked tables with exactly the same scripts and ROM on both hosts.
use super::{Game, PageLibraries, PageRoms, Resources, RomSource};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

struct BundleRom(vpw_table::EmbeddedRom);

impl RomSource for BundleRom {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        self.0.read(set)
    }

    fn cmos(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

pub(super) fn resources(roms: PageRoms) -> Result<Resources, JsValue> {
    let rom = roms
        .0
        .ok_or_else(|| JsValue::from_str("Ranked play requires embedded firmware"))?;
    Ok(Resources::new(Rc::new(PageLibraries))
        .with_roms(Rc::new(BundleRom(rom)))
        .with_clock(Rc::new(vpw_game::NoClock)))
}

/// Executed in a fresh, headless WASM instance by the verifier. No graphics adapter,
/// saved machine state, player credentials or client-provided game code are needed.
#[wasm_bindgen(js_name = verifyRankedGame)]
pub fn verify_ranked_game(bytes: Vec<u8>, seed: u32, inputs: &str) -> Result<String, JsValue> {
    let replay = serde_json::from_str(inputs).map_err(|_| JsValue::from_str("Invalid inputs"))?;
    let mut parsed = vpw_table::ParsedTable::from_bytes(&bytes)
        .map_err(|_| JsValue::from_str("Invalid verifier bundle"))?;
    let glass = vpw_table::embedded_backglass(&bytes).ok().flatten();
    drop(bytes);
    let mut resources = resources(PageRoms(parsed.embedded_rom.take()))?;
    let (vpx, mut scene, _) = parsed.into_player_scene();
    resources.backglass =
        vpw_render::direct_b2s::Backglass::bind(&mut scene, glass.as_deref(), false)
            .map(|glass| glass.layout.clone());
    let mut table = Game::load(&vpx, &mut scene, resources)
        .map_err(|_| JsValue::from_str("Invalid ranked game"))?;
    table
        .start()
        .map_err(|_| JsValue::from_str("Could not start ranked game"))?;
    table.start_ranked(seed);
    let result = table.replay_ranked(&replay);
    Ok(result.map_or_else(
        || "null".into(),
        |game| {
            let mut report = game.report();
            report["replay"] = table.seal_replay().unwrap_or_default();
            report.to_string()
        },
    ))
}

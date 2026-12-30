//! Temporary cabinet review session owned by a dedicated browser worker.
use vpw_table::launcher::artwork::Proofs;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct CabinetProofs(Proofs);

#[wasm_bindgen]
impl CabinetProofs {
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8], panels: &str) -> Result<Self, JsError> {
        Ok(Self(Proofs::from_vpx(bytes, panels)?))
    }

    #[wasm_bindgen(js_name = addPrint)]
    pub fn add_print(&mut self, surface: &str, png: &[u8]) -> Result<(), JsError> {
        Ok(self.0.add_print(surface, png)?)
    }

    pub fn render(&self, surface: &str, mapping: &str) -> Result<Vec<u8>, JsError> {
        Ok(self.0.render(surface, mapping)?)
    }
}

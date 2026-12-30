use super::with_player;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name=hasFlexVideos)]
pub fn has_videos() -> bool {
    with_player(|p| p.table.as_ref().is_some_and(|t| t.flex_dmd().has_videos())).unwrap_or(false)
}

#[wasm_bindgen(js_name=flexVideoRequests)]
pub fn requests() -> String {
    with_player(|p| {
        let requests = p.table.as_ref()?.flex_dmd().video_requests();
        serde_json::to_string(&requests).ok()
    })
    .flatten()
    .unwrap_or_else(|| "[]".into())
}

#[wasm_bindgen(js_name=flexVideoBytes)]
pub fn bytes(id: u32) -> Vec<u8> {
    with_player(|p| p.table.as_ref()?.flex_dmd().video_bytes(id))
        .flatten()
        .unwrap_or_default()
}

#[wasm_bindgen(js_name=flexVideoFrame)]
pub fn frame(id: u32, width: u32, height: u32, duration: f64, pixels: Vec<u8>) {
    with_player(|p| {
        if let Some(t) = &p.table {
            t.flex_dmd()
                .video_frame(id, width, height, duration, pixels);
        }
    });
}

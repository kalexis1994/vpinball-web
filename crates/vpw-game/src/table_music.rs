//! External PlayMusic tracks are decoded by the platform. The completion
//! token prevents stopped or replaced tracks from firing MusicDone.
use super::{Game, GameState, Object, Rc, Value, VbResult};

#[derive(Default)]
pub(super) struct Track {
    generation: u32,
    path: String,
    volume: f64,
}

pub(super) struct MusicCommand {
    pub state: Rc<GameState>,
    pub play: bool,
}

impl Object for MusicCommand {
    fn type_name(&self) -> &'static str {
        if self.play { "PlayMusic" } else { "EndMusic" }
    }

    fn get(&self, _: &str, args: &[Value]) -> VbResult<Value> {
        let (path, volume) = if self.play {
            let Some(file) = args.first() else {
                return Ok(Value::Empty);
            };
            let path = file.to_str()?.replace('\\', "/").to_lowercase();
            let volume = args.get(1).and_then(|v| v.to_number().ok()).unwrap_or(1.);
            (path, volume.clamp(0., 1.))
        } else {
            (String::new(), 0.)
        };
        let mut track = self.state.music.borrow_mut();
        *track = Track {
            generation: track.generation.wrapping_add(1),
            path,
            volume,
        };
        Ok(Value::Empty)
    }
}

impl Game {
    pub fn music_track(&self) -> serde_json::Value {
        let track = self.state.music.borrow();
        serde_json::json!({"generation":track.generation,"path":track.path,"volume":track.volume})
    }

    pub fn music_finished(&mut self, generation: u32) {
        let mut track = self.state.music.borrow_mut();
        if generation != track.generation || track.path.is_empty() {
            return;
        }
        track.path.clear();
        drop(track);
        if let Some(handler) = self.handler("MusicDone")
            && let Err(error) = self.script.call(&handler, &[])
        {
            log::error!("{handler}: {error}");
        }
    }
}

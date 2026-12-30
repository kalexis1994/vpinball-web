//! Compare renderer inputs and timer state at fixed times across local builds
//! made with the same Rust toolchain. No browser timing enters this replay.
use std::hash::{DefaultHasher, Hash, Hasher};
use vpw_game::{Game, items::Kind};

pub fn print_frame(tick: u32, game: &Game) {
    let mut visuals = DefaultHasher::new();
    let mut timers = DefaultHasher::new();
    let mut balls = DefaultHasher::new();
    for ball in &game.engine.borrow().balls {
        ball.id.hash(&mut balls);
        ball.pos.to_array().map(f32::to_bits).hash(&mut balls);
        game.ball_visible(ball.id).hash(&mut balls);
    }
    for item in game.items().iter() {
        if item.timer.enabled.get() {
            item.index.hash(&mut timers);
            item.timer.interval.get().to_bits().hash(&mut timers);
            item.timer.due_ms.get().to_bits().hash(&mut timers);
        }
        item.visible().hash(&mut visuals);
        match item.kind {
            Kind::Light => item.light_level().to_bits().hash(&mut visuals),
            Kind::Flasher => format!("{:?}", item.flasher_state()).hash(&mut visuals),
            _ if item.drops() => item.drop_offset().to_bits().hash(&mut visuals),
            _ => {}
        }
    }
    for index in 0..game.parts().len() {
        game.part_transform(index)
            .to_cols_array()
            .map(f32::to_bits)
            .hash(&mut visuals);
        game.part_image_override(index).hash(&mut visuals);
        if let Some(material) = game.part_appearance(index) {
            material.opacity.to_bits().hash(&mut visuals);
            material.lighting.to_bits().hash(&mut visuals);
            material.tint.map(f32::to_bits).hash(&mut visuals);
        }
    }
    println!(
        "trace {tick} {} {:016x} {:016x} {:016x}",
        game.handlers_fired(),
        timers.finish(),
        balls.finish(),
        visuals.finish()
    );
}

//! Shared table presentation and switch timings for native and browser hosts.
mod display;
pub mod touch_switches;
pub use display::{draw_display, segment_raster};

use vpw_game::Game;
use vpw_render::{TableRenderer, camera::View};

/// Copies the state of the physics into the renderer's matrices.
///
/// Once per frame and not once per physics step: at 1000 Hz against 60 frames
/// per second, writing them every step would be sixteen uploads nobody ever
/// sees.
pub fn sync(table: &mut Game, renderer: &mut TableRenderer, dt_ms: f32) {
    renderer.set_table_lighting(table.lighting_settings());
    let queue = renderer.queue().clone();

    // The lamps first, and on their own borrow. This is what a table's lights
    // actually are: the file has them nearly all off, because they are the
    // *game's* lamps and the game turns them on — so a port that does not push
    // the script's state every frame draws a playfield that is permanently
    // dark, however well everything else works.
    {
        let lights = renderer.lights_mut();
        for i in 0..lights.names.len() {
            if let Some(item) = table.items().get(&lights.names[i])
                && let Some(lamp) = item.lamp()
            {
                lights.sync_lamp(i, &lamp);
            } else {
                lights.animate(i, 1.0, 1.0, dt_ms);
            }
        }
    }

    // Missing links leave the authored layer at full strength. Resolve hidden
    // bulbs too, since the table may replace the bulb with baked artwork.
    let lightmap_scale = |name: Option<&str>| {
        name.and_then(|name| table.items().get(name))
            .and_then(|item| item.lightmap_scale())
            .unwrap_or(1.0)
    };
    {
        let (flashers, device, queue) = renderer.flashers_mut();
        for i in 0..flashers.names.len() {
            let Some(item) = table.items().get(&flashers.names[i]) else {
                continue;
            };
            let light_scale = lightmap_scale(flashers.light_map(i));
            flashers.set_state(device, queue, i, &item.flasher_state(), light_scale);
        }
    }

    for index in 0..table.parts().len() {
        if let Some(image) = table.part_image_override(index) {
            renderer.set_part_image(index, &image);
        }
    }
    let shadows = renderer.graphics().shadows;
    let show_room = renderer.view() == View::Cabinet;
    let Some(dynamic) = renderer.dynamic_mut() else {
        return;
    };

    for i in 0..table.parts().len() {
        if let Some(appearance) = table.part_appearance(i) {
            dynamic.set_part_tint(&queue, i, appearance.tint);
            dynamic.set_part_appearance(&queue, i, appearance.opacity, appearance.lighting);
        }
        // Through the table rather than off the part: a primitive is placed by
        // the script, and only the table knows what the script has written.
        dynamic.set_part_transform(&queue, i, table.part_transform(i));
        dynamic.set_part_visible(
            i,
            table.part_visible(i) && (show_room || !table.parts()[i].mesh.scenery),
        );
    }

    let engine = table.engine.borrow();
    for slot in 0..vpw_render::MAX_BALLS {
        let m = engine
            .balls
            .get(slot)
            .filter(|b| table.ball_visible(b.id))
            .map(|b| vpw_table::ball::transform(b.pos, b.radius, b.orientation, b.locked));
        dynamic.set_ball_pose(&queue, slot, m, shadows);
    }
}

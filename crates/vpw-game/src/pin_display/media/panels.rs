//! PinUp auxiliary outputs share their parent's canvas via percentage bounds.
use super::{Clip, Media, columns};
use std::collections::BTreeMap;

pub struct Panel {
    pub parent: u32,
    pub rect: [f32; 4],
    pub channel: Media,
    pub foreground: bool,
}

pub(super) fn placement(screen: u32, position: &str) -> Option<(u32, [f32; 4])> {
    if position.trim().is_empty() {
        return matches!(screen, 0 | 2).then_some((screen, [0., 0., 1., 1.]));
    }
    let mut parts = position.split(',').map(str::trim);
    let parent = parts.next()?.parse().ok()?;
    if !matches!(parent, 0 | 2) {
        return None;
    }
    let mut rect = [0.; 4];
    for value in &mut rect {
        *value = parts.next()?.parse::<f32>().ok()? / 100.;
        if !(0.0..=1.0).contains(value) {
            return None;
        }
    }
    rect[2] = rect[2].min(1. - rect[0]);
    rect[3] = rect[3].min(1. - rect[1]);
    (rect[2] > 0. && rect[3] > 0.).then_some((parent, rect))
}

pub(super) fn parse(screens: &str) -> BTreeMap<u32, Panel> {
    let mut panels = BTreeMap::new();
    for line in screens.lines() {
        let fields = columns(line.trim());
        if fields.len() < 6 || fields[5].eq_ignore_ascii_case("off") {
            continue;
        }
        let Ok(screen) = fields[0].parse::<u32>() else {
            continue;
        };
        if screen == 1 || panels.len() >= 8 {
            continue;
        }
        let Some((parent, rect)) = placement(screen, fields.get(7).map_or("", String::as_str))
        else {
            continue;
        };
        let mut channel = Media {
            configured: true,
            screen_volume: fields
                .get(6)
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0),
            ..Media::default()
        };
        if !fields[2].is_empty() && !fields[3].is_empty() {
            channel.select(Clip {
                path: format!("{}/{}", fields[2], fields[3]).to_ascii_lowercase(),
                volume: -1,
                priority: 0,
                mode: "setbg".into(),
                length_ms: 0,
                hide_labels: false,
            });
        }
        panels.insert(
            screen,
            Panel {
                parent,
                rect,
                channel,
                foreground: fields[5].eq_ignore_ascii_case("forceon"),
            },
        );
    }
    panels
}

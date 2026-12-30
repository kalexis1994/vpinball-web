//! Project attribution and links to the upstream repositories.
use super::{Page, branding};
use crate::{GlyphAtlas, Rect, theme::*, widgets};
use vpw_math::Vec2;

const PROJECTS: &str = "Original projects on GitHub";

pub(super) fn draw(page: &mut Page) {
    page.header();
    page.nodes.last_mut().unwrap().label = "Back to settings".into();
    page.start_body();

    let column = page.column_with_limit(620.);
    let available = page.frame.size.y - 84.;
    let compact = available < 340.;
    let height = (available - 16.).min(370.);
    let top = 84. + (available - height) * 0.5;
    let panel = Rect::new(column.origin.x, top, column.size.x, height);
    widgets::plate(&mut page.frame, panel, 12., LINE);
    widgets::plate(&mut page.frame, panel.expand(-1.5), 11., PANEL);

    let center = page.frame.size.x * 0.5;
    let width = (panel.size.x - 32.).min(500.);
    let left = center - width * 0.5;
    let title_size = (height * 0.15).min(width / GlyphAtlas::width_in_em(branding::NAME));
    widgets::title(
        &mut page.frame,
        branding::NAME,
        Vec2::new(center, top + height * 0.16),
        title_size,
        width,
    );
    widgets::ribbon(
        &mut page.frame,
        Rect::new(center - 48., top + height * 0.27, 96., 6.),
    );

    let description = Rect::new(left, top + height * 0.32, width, height * 0.34);
    draw_description(page, description);

    let link_height = if compact { 42. } else { 50. };
    let link_top = top + height - link_height - if compact { 10. } else { 24. };
    let heading = Rect::new(left, link_top - if compact { 24. } else { 34. }, width, 20.);
    page.frame.label(PROJECTS, heading, 13., ICE);
    page.node("", PROJECTS, "text", heading);

    let link_width = (width - 12.) * 0.5;
    for (index, project) in [branding::VISUAL_PINBALL, branding::PINMAME]
        .iter()
        .enumerate()
    {
        let x = left + index as f32 * (link_width + 12.);
        let bounds = Rect::new(x, link_top, link_width, link_height);
        page.button_face(project.id, project.name, bounds, false);
        project.link(page, bounds);
    }
}

fn draw_description(page: &mut Page, bounds: Rect) {
    // Keep project and technology names intact at both line lengths.
    let lines: &[&str] = if bounds.size.x < 420. {
        &[
            "An unofficial, open-source",
            "Rust port of Visual Pinball",
            "and PinMAME, built for",
            "the web using WebAssembly",
            "and WebGPU.",
        ]
    } else {
        &[
            "An unofficial, open-source Rust port of",
            "Visual Pinball and PinMAME, built for the",
            "web using WebAssembly and WebGPU.",
        ]
    };
    let line_height = (bounds.size.y / lines.len() as f32).min(28.);
    let mut font = (line_height * 0.74).min(18.);
    for line in lines {
        font = font.min(bounds.size.x / GlyphAtlas::width_in_em(line));
    }
    let mut y = bounds.origin.y + (bounds.size.y - line_height * lines.len() as f32) * 0.5;
    for line in lines {
        let row = Rect::new(bounds.origin.x, y, bounds.size.x, line_height);
        page.frame.label(line, row, font, PAPER);
        y += line_height;
    }
    page.node("", &lines.join(" "), "text", bounds);
}

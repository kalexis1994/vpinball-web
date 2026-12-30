//! Shared launcher wordmark and upstream project attribution.
use super::Page;
use crate::{GlyphAtlas, Rect, theme::*, widgets};
use vpw_math::Vec2;

pub(super) const NAME: &str = "VPINBALL";
const CREDIT: &str = "Powered by";
const PROJECT: &str = "Visual Pinball";
const REPOSITORY: &str = "https://github.com/vpinball/vpinball";

pub(super) fn draw(page: &mut Page, center: Vec2, width: f32, title_em: f32, credit_em: f32) {
    let em = title_em.min(width / GlyphAtlas::width_in_em(NAME));
    widgets::title(&mut page.frame, NAME, center, em, width);
    page.node(
        "",
        NAME,
        "heading",
        Rect::new(center.x - width / 2., center.y - em / 2., width, em),
    );

    let prefix = GlyphAtlas::width_in_em(CREDIT);
    let project = GlyphAtlas::width_in_em(PROJECT);
    let units = prefix + 0.48 + project;
    let font = credit_em.min(width / (units + 2.));
    let left = center.x - units * font * 0.5;
    let top = center.y + em * 0.56;
    let height = font * 1.85;
    let strip = Rect::new(left - font, top, (units + 2.) * font, height);
    let focused = page.focus == "upstream";
    page.frame
        .fill(strip, 0., if focused { SUN } else { CHERRY })
        .slant = 0.28;

    let prefix_box = Rect::new(left, top, prefix * font, height);
    let link = Rect::new(left + (prefix + 0.48) * font, top, project * font, height);
    page.frame.label(CREDIT, prefix_box, font, NIGHT);
    page.frame.label(PROJECT, link, font, NIGHT);
    page.frame.fill(
        Rect::new(link.origin.x, top + height * 0.82, link.size.x, 1.),
        0.,
        NIGHT,
    );
    page.node("", CREDIT, "text", prefix_box);
    let hit = Rect::new(link.origin.x, top, link.size.x + font, height.max(32.));
    page.node("upstream", PROJECT, "link", hit).value = Some(REPOSITORY.into());
}

//! Replacement reel panel for a VPX with cabinet art but no external glass.
use super::{
    Bulb,
    reels::{Reel, Source},
};
use image::{GrayImage, Rgba, RgbaImage, imageops};
use vpw_math::Vec2;
use vpw_ui::{Frame, GlyphAtlas};

fn label(
    image: &mut RgbaImage,
    atlas: &GrayImage,
    text: &str,
    center: [u32; 2],
    em: f32,
    ink: [u8; 4],
) {
    let mut frame = Frame::new(Vec2::new(image.width() as f32, image.height() as f32));
    frame.text(
        text,
        Vec2::new(center[0] as f32, center[1] as f32),
        true,
        em,
        image.width() as f32,
        ink,
    );
    for q in frame.quads {
        let Some(uv) = q.uv else {
            continue;
        };
        let mut tile = imageops::crop_imm(
            atlas,
            (uv.origin.x * atlas.width() as f32).round() as u32,
            (uv.origin.y * atlas.height() as f32).round() as u32,
            64,
            64,
        )
        .to_image();
        let side = q.bounds.size.x.round() as u32;
        tile = imageops::resize(&tile, side, side, imageops::FilterType::Triangle);
        let mut stamp = RgbaImage::from_pixel(side, side, Rgba(ink));
        for (pixel, coverage) in stamp.pixels_mut().zip(tile.pixels()) {
            pixel[3] = coverage[0];
        }
        imageops::overlay(
            image,
            &stamp,
            q.bounds.origin.x.round() as i64,
            q.bounds.origin.y.round() as i64,
        );
    }
}

fn drum(atlas: &GrayImage, digit: u32) -> RgbaImage {
    let mut face = RgbaImage::from_fn(68, 88, |x, y| {
        let edge = (y as f32 / 87. - 0.48).abs();
        let edge_shadow = if (3..65).contains(&x) { 0. } else { 35. };
        let shade = (128. * edge * edge * 3. + edge_shadow) as u8;
        Rgba([255 - shade, 240 - shade, 202 - shade, 255])
    });
    label(
        &mut face,
        atlas,
        &digit.to_string(),
        [34, 44],
        56.,
        [28, 22, 25, 255],
    );
    face
}

pub(super) fn generate(glass: &mut RgbaImage) -> (Vec<Reel>, Vec<Bulb>) {
    let atlas = image::load_from_memory(GlyphAtlas::PNG)
        .expect("bundled menu font")
        .into_luma8();
    let x = (glass.width() - 384) / 2;
    let y = (glass.height() - 260) / 2;
    let mut plate = RgbaImage::from_fn(384, 260, |i, j| {
        let edge = i.min(383 - i).min(j.min(259 - j));
        let rgb = match edge {
            0..=2 => [11, 9, 14, 255],
            3..=6 => [201, 169, 113, 255],
            7..=10 => [75, 51, 35, 255],
            _ => [22, 20, 27, 255],
        };
        Rgba(rgb)
    });
    let gold = [254, 199, 104, 255];
    label(&mut plate, &atlas, "SCORE", [192, 32], 26., gold);
    label(&mut plate, &atlas, "BALL", [68, 182], 19., gold);
    label(&mut plate, &atlas, "CREDITS", [305, 182], 18., gold);
    let mut reels = vec![];
    let faces: Vec<_> = (0..10).map(|n| drum(&atlas, n)).collect();
    for i in 0..4 {
        reels.push(Reel {
            x: x + 38 + 80 * i,
            y: y + 55,
            faces: faces.clone(),
            source: Source::Score {
                digit: i as u16 + 1,
                display: 1,
                player: 1,
                places: 3 - i,
            },
            last: None,
        });
    }
    for (left, source) in [(45, Source::Ball), (282, Source::Credits)] {
        reels.push(Reel {
            x: x + left,
            y: y + 197,
            faces: faces
                .iter()
                .map(|face| imageops::resize(face, 46, 43, imageops::FilterType::Triangle))
                .collect(),
            source,
            last: None,
        });
    }
    let mut bulbs = vec![];
    for (id, text, top) in [(33, "TILT", 164), (35, "GAME OVER", 204)] {
        let mut lit = RgbaImage::new(172, 40);
        label(&mut lit, &atlas, text, [86, 20], 22., [255, 93, 56, 255]);
        bulbs.push(Bulb {
            output: None,
            inverted: false,
            order: 0,
            x: x + 106,
            y: y + top,
            id,
            value: 0,
            lit,
            name: String::new(),
            initial: false,
        });
    }
    imageops::overlay(glass, &plate, x.into(), y.into());
    (reels, bulbs)
}

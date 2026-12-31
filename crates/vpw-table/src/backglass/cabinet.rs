//! Fit the generated desktop glass and score to a cabinet with two blank faces.
//! Hybrid tables can keep both source panels in hidden VR flashers. Their VR
//! coordinates refer to a different cabinet, so only reuse the art and size.

use super::{ART_WIDTH, GlassArt};
use crate::backbox::Backbox;
use crate::flasher::{BlendMode, Flasher, RenderMode};
use crate::geometry::{Bounds, Image, Mesh};
use vpw_math::Vec3;

#[cfg(test)]
mod tests;

pub(crate) struct Cabinet {
    pub art: GlassArt,
    pub glass: Backbox,
    pub display: Backbox,
}

/// A VR setup card can stand just in front of the rear edge, inside the
/// generated desktop glass. Test the transformed polygon, since a wide glow
/// at the same depth can extend all the way down to the playfield.
pub(crate) fn covers_generated_glass(f: &Flasher, field: Bounds, glass: Bounds) -> bool {
    if f.mode != RenderMode::Flasher
        || f.state.blend_mode != BlendMode::Painted
        || f.light_map.is_some()
        || f.state.image_a.is_empty()
        || !(glass.min.z..=glass.max.z).contains(&f.state.height)
    {
        return false;
    }

    let transform = f.transform(&f.state);
    if transform.transform_vector3(Vec3::Z).y.abs() < 15_f32.to_radians().cos() {
        return false;
    }
    // Allow the panel to sit forward by the overhang of a standard backbox.
    let width = field.size().x;
    let front = field.min.y + width * 0.1;
    let mut left = f.center.x;
    let mut right = f.center.x;
    for vertex in &f.vertices {
        let [x, y] = vertex.pos;
        let p = transform.transform_point3(Vec3::new(x, y, 0.));
        if !(glass.min.x..=glass.max.x).contains(&p.x)
            || !(glass.min.y..=front).contains(&p.y)
            || !(glass.min.z..=glass.max.z).contains(&p.z)
        {
            return false;
        }
        left = left.min(p.x);
        right = right.max(p.x);
    }
    right - left >= width * 0.9
}

pub(crate) fn fit(
    playfield: Bounds,
    meshes: &[Mesh],
    flashers: &[Flasher],
    images: &[Image],
    vpx: &vpin::vpx::VPX,
) -> Option<Cabinet> {
    let width = playfield.size().x;
    let upright =
        |f: &&Flasher| f.center.y < playfield.min.y && (f.state.rot[0].abs() - 90.).abs() < 15.;
    let dmd = flashers
        .iter()
        .filter(upright)
        .find(|f| f.mode == RenderMode::Dmd)?;
    let group = vpx
        .collections
        .iter()
        .find(|c| c.name.to_ascii_lowercase().contains("backglass"))?;
    let (panel, image) = flashers
        .iter()
        .filter(upright)
        .filter(|f| {
            f.mode == RenderMode::Flasher
                && f.state.height > dmd.state.height
                && group
                    .items
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&f.name))
                && panel_width(f) >= width * 0.9
        })
        .filter_map(|f| {
            let image = images
                .iter()
                .find(|i| i.name.eq_ignore_ascii_case(&f.state.image_a))?;
            Some((f, image))
        })
        .max_by_key(|(_, image)| {
            let name = image.name.to_ascii_lowercase();
            (
                !name.contains("dark"),
                u64::from(image.width) * u64::from(image.height),
            )
        })?;

    // Require both faces on the same shell spanning the playfield. This
    // excludes detached VR scenery and single illuminated signs.
    let (shell, mut glass, mut display) = meshes
        .iter()
        .filter(|mesh| {
            mesh.bounds().is_some_and(|b| {
                b.min.y < playfield.min.y
                    && b.max.y > playfield.center().y
                    && b.max.z > panel.state.height
            })
        })
        .filter_map(|mesh| {
            let glass = face(mesh, playfield, panel.state.height)?;
            let display = face(mesh, playfield, dmd.state.height)?;
            let distance = (glass.center.z - panel.state.height).abs()
                + (display.center.z - dmd.state.height).abs();
            (glass.center.z > display.center.z).then_some((distance, (mesh, glass, display)))
        })
        // The same table can carry both desktop and full-screen shells.
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    let (pixels, w, h) = crate::backdrop::decoded(image)?;
    if w == 0 || h == 0 {
        return None;
    }
    clear_top_trim(shell, &mut glass);
    glass.width = glass.width.min(glass.height * w as f32 / h as f32);
    glass.height = glass.width * h as f32 / w as f32;
    display.width = panel_width(dmd).min(display.width).min(display.height * 4.);
    display.height = display.width / 4.;
    let (rgba, width, height) = crate::backdrop::downscale(&pixels, w, h, ART_WIDTH);
    Some(Cabinet {
        art: GlassArt {
            rgba,
            width,
            height,
            windows: Vec::new(),
        },
        glass,
        display,
    })
}

/// A projecting cabinet lip hides the top of a recessed glass when viewed
/// from above. Keep the lower edge fixed and reserve space for the trim.
fn clear_top_trim(shell: &Mesh, glass: &mut Backbox) {
    let top = glass.corners()[2];
    let overhang = shell
        .vertices
        .iter()
        .map(|v| shell.transform.transform_point3(v.pos.into()))
        .filter(|p| (p.z - top.z).abs() < glass.height * 0.05)
        .map(|p| p.y - top.y)
        .fold(0., f32::max);
    // Allow a 45-degree sight line to the upper edge, excluding room geometry.
    if overhang > 0. && overhang < glass.height * 0.25 {
        let up = Vec3::new(0., -glass.lean.sin(), glass.lean.cos());
        glass.center -= up * (overhang * 0.5);
        glass.height -= overhang;
    }
}

fn panel_width(flasher: &Flasher) -> f32 {
    flasher
        .vertices
        .iter()
        .map(|v| (v.pos[0] - flasher.center.x).abs())
        .fold(0., f32::max)
        * 2.
}

/// Find the frontmost near-vertical rectangle at the authored panel height.
/// Each triangle of a split quad spans its full width and height.
fn face(mesh: &Mesh, field: Bounds, height: f32) -> Option<Backbox> {
    let width = field.size().x;
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|indices| {
            let point = |i: u32| {
                mesh.transform
                    .transform_point3(mesh.vertices[i as usize].pos.into())
            };
            let [a, b, c] = indices.map(point);
            let min = a.min(b).min(c);
            let max = a.max(b).max(c);
            let size = max - min;
            let center = (min + max) * 0.5;
            if !(min.z..max.z).contains(&height)
                || !(0.9 * width..1.6 * width).contains(&size.x)
                || (center.x - field.center().x).abs() > width * 0.1
                || (center.y - field.min.y).abs() > width * 0.15
                || size.z < width * 0.2
            {
                return None;
            }
            let normal = (b - a).cross(c - a).try_normalize()?;
            if normal.x.abs() > 0.01 || normal.y.abs() < 0.95 {
                return None;
            }
            let lean = (normal.z / normal.y).atan();
            // Move clear of the opaque face, including at the far clipping range.
            let center = center + Vec3::new(0., lean.cos(), lean.sin()) * (width * 0.003);
            Some(Backbox {
                center,
                width: size.x,
                height: size.y.hypot(size.z),
                lean,
            })
        })
        .max_by(|a, b| a.center.y.total_cmp(&b.center.y))
}

//! Conservative light lists in table space. A bulb touches a span on each
//! axis. Intersecting two masks in the shader gives the candidate list for a
//! cell, independent of camera, resolution, MSAA and reflection projection.

use crate::scene::MAX_GI_BULBS;

const COLUMNS: usize = 16;
const ROWS: usize = 32;
const _: () = assert!(MAX_GI_BULBS == u32::BITS as usize);

// Uniform array elements have a 16-byte stride. Pack four masks per vector.
pub(crate) type AxisMasks = [[u32; 4]; (COLUMNS + ROWS) / 4];

pub(crate) fn diffuse_masks(field: [f32; 4], bulbs: &[[[f32; 4]; 2]]) -> AxisMasks {
    let mut masks = AxisMasks::default();
    let (columns, rows) = masks.as_flattened_mut().split_at_mut(COLUMNS);
    for (index, [position, color]) in bulbs.iter().take(MAX_GI_BULBS).enumerate() {
        // Baked bulbs still occupy their original slots for metal highlights.
        if color[3] < 0.0 {
            continue;
        }
        let radius = position[3].recip();
        let bit = 1 << index;
        mark_span(columns, bit, position[0], radius, field[0], field[2]);
        mark_span(rows, bit, position[1], radius, field[1], field[3]);
    }
    masks
}

fn mark_span(axis: &mut [u32], bit: u32, center: f32, radius: f32, origin: f32, scale: f32) {
    let bins = axis.len() as f32;
    let middle = (center - origin) * scale * bins;
    // Round outwards across cell boundaries. The fragment still evaluates
    // the exact three-dimensional distance, including the original cutoff.
    let reach = radius * scale * bins;
    if !middle.is_finite() || !reach.is_finite() || radius <= 0.0 || scale <= 0.0 {
        for mask in axis {
            *mask |= bit;
        }
        return;
    }
    let pad = 16.0 * f32::EPSILON * (middle.abs() + reach + bins);
    // Outside the field both producer and consumer clamp to the end bins.
    let last = axis.len() - 1;
    let start = ((middle - reach - pad) as usize).min(last);
    let end = ((middle + reach + pad) as usize).min(last);
    for mask in &mut axis[start..=end] {
        *mask |= bit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidates(masks: &AxisMasks, x: f32, y: f32) -> u32 {
        let entries = masks.as_flattened();
        entries[(x as usize).min(COLUMNS - 1)] & entries[COLUMNS + (y as usize).min(ROWS - 1)]
    }

    #[test]
    fn masks_preserve_slot_order_and_exclude_baked_and_distant_bulbs() {
        let mut bulbs = [[[8., 16., 0., 1.], [1.; 4]]; MAX_GI_BULBS];
        bulbs[0][0][0] = 0.;
        bulbs[1][1][3] = -1.;
        let masks = diffuse_masks([0., 0., 1. / 16., 1. / 32.], &bulbs);
        assert_eq!(candidates(&masks, 8., 16.), u32::MAX << 2);
        assert_eq!(candidates(&masks, 0., 16.), 1);
        assert_eq!(candidates(&masks, 8., 10.), 0);
    }

    #[test]
    fn every_point_inside_the_radius_keeps_its_bulb_even_outside_the_field() {
        let field = [-300., 100., 1. / 800., 1. / 1600.];
        for center in [-1024., -300., -25., 0., 499.99997, 1650., 2000.] {
            for radius in [0.01_f32, 25., 50., 199.99, 2000.] {
                let masks =
                    diffuse_masks(field, &[[[center, center, 5., radius.recip()], [1.; 4]]]);
                for i in -100..=100 {
                    let delta = radius * i as f32 / 100.;
                    let x = (center + delta - field[0]) * field[2] * COLUMNS as f32;
                    let y = (center - delta - field[1]) * field[3] * ROWS as f32;
                    assert_eq!(candidates(&masks, x, y), 1);
                }
            }
        }
    }
}

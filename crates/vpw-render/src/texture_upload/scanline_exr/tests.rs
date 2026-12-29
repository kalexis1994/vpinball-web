use super::*;
use exr::prelude::{Encoding, Image, SpecificChannels, WritableImage, f16};

fn fixture(alpha: bool) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    let rgb = |position: exr::math::Vec2<usize>| {
        (
            f16::from_f32(position.x() as f32),
            f16::from_f32(position.y() as f32),
            f16::NEG_ONE,
        )
    };
    let size = (19, 35);
    if alpha {
        let channels = SpecificChannels::rgba(move |position| {
            let (r, g, b) = rgb(position);
            (r, g, b, f16::from_f32(0.25))
        });
        Image::from_encoded_channels(size, Encoding::SMALL_LOSSLESS, channels)
            .write()
            .to_buffered(&mut buffer)
            .unwrap();
    } else {
        Image::from_encoded_channels(size, Encoding::SMALL_LOSSLESS, SpecificChannels::rgb(rgb))
            .write()
            .to_buffered(&mut buffer)
            .unwrap();
    }
    buffer.into_inner()
}

#[test]
fn streamed_half_samples_match_full_decode_including_last_partial_block() {
    for alpha in [false, true] {
        let bytes = fixture(alpha);
        let reference = image::load_from_memory(&bytes).unwrap().into_rgba32f();
        let expected: Vec<_> = reference
            .as_raw()
            .iter()
            .map(|value| f16::from_f32(value.clamp(0., 65504.)).to_bits())
            .collect();
        let mut actual = vec![0; expected.len()];
        let mut sizes = Vec::new();
        ScanlineExr::open(&bytes, &wgpu::Limits::default())
            .unwrap()
            .stream(|y, rows, pixels| {
                sizes.push(rows);
                let offset = y as usize * 19 * 4;
                actual[offset..offset + pixels.len()].copy_from_slice(pixels);
            })
            .unwrap();
        assert_eq!(sizes, [16, 16, 3]);
        assert_eq!(actual, expected);
    }
}

#[test]
fn incomplete_blocks_are_rejected_and_small_devices_keep_the_resize_path() {
    let mut bytes = fixture(false);
    let small = wgpu::Limits {
        max_texture_dimension_2d: 16,
        ..Default::default()
    };
    assert!(ScanlineExr::open(&bytes, &small).is_none());
    bytes.truncate(bytes.len() - 7);
    let atlas = ScanlineExr::open(&bytes, &wgpu::Limits::default()).unwrap();
    assert!(atlas.stream(|_, _, _| {}).is_none());
}

#[test]
fn half_range_matches_the_float_upload_clamp() {
    for bits in 0..=u16::MAX {
        let value = f16::from_bits(bits);
        if !value.is_nan() {
            let reference = f16::from_f32(value.to_f32().clamp(0., 65504.));
            assert_eq!(clamp_half(bits), reference.to_bits());
        }
    }
}

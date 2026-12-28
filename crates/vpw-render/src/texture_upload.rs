//! Size table art for both the texture and the temporary upload buffer.

use image::{ImageBuffer, Rgba};
use wgpu::util::DeviceExt;

fn staging_bytes(width: u32, height: u32) -> u64 {
    // Dawn may initialize the entire texture before the first partial write.
    // Count padded rows even when the source pixels are tightly packed.
    let stride =
        (u64::from(width) * 4).next_multiple_of(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
    stride.saturating_mul(u64::from(height))
}

pub(crate) fn device_limits(defaults: wgpu::Limits, adapter: wgpu::Limits) -> wgpu::Limits {
    // This grants permission to stage one full RGBA8 image. It allocates
    // nothing up front. Limit the request to a 16K square even on larger GPUs.
    let side = adapter.max_texture_dimension_2d.min(16384);
    let buffer_size = defaults
        .max_buffer_size
        .max(staging_bytes(side, side))
        .min(adapter.max_buffer_size);
    let mut limits = defaults.using_resolution(adapter);
    limits.max_buffer_size = buffer_size;
    limits
}

fn fitted_size(width: u32, height: u32, limits: &wgpu::Limits) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let longest = width.max(height);
    let dimensions = |side: u32| {
        let scale = |n| ((u64::from(n) * u64::from(side)) / u64::from(longest)).max(1) as u32;
        (scale(width), scale(height))
    };
    let fits = |side| {
        let (w, h) = dimensions(side);
        staging_bytes(w, h) <= limits.max_buffer_size
    };
    let mut upper = longest.min(limits.max_texture_dimension_2d);
    if upper > 0 && fits(upper) {
        return Some(dimensions(upper));
    }
    // Find the largest proportional image that fits after row alignment.
    let mut lower = 0;
    while lower < upper {
        let mid = lower + (upper - lower).div_ceil(2);
        if fits(mid) {
            lower = mid;
        } else {
            upper = mid - 1;
        }
    }
    (lower > 0).then(|| dimensions(lower))
}

pub(crate) fn create_table_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    name: &str,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Option<wgpu::Texture> {
    let (w, h) = fitted_size(width, height, &device.limits())?;
    let source = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, pixels)?;
    let resized;
    let data = if (w, h) == (width, height) {
        pixels
    } else {
        log::warn!("Scaling {name} from {width}x{height} to {w}x{h} for this device");
        resized = image::imageops::thumbnail(&source, w, h);
        resized.as_raw().as_slice()
    };
    Some(device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(side: u32, bytes: u64) -> wgpu::Limits {
        device_limits(
            wgpu::Limits::downlevel_webgl2_defaults(),
            wgpu::Limits {
                max_texture_dimension_2d: side,
                max_buffer_size: bytes,
                ..Default::default()
            },
        )
    }

    #[test]
    fn f14_plastics_keep_full_resolution_on_a_capable_adapter() {
        let device = limits(16384, 2 << 30);
        assert_eq!(device.max_buffer_size, 1 << 30);
        assert_eq!(staging_bytes(15000, 8794), 529_047_040);
        assert_eq!(fitted_size(15000, 8794, &device), Some((15000, 8794)));
    }

    #[test]
    fn f14_plastics_fit_a_smaller_buffer_even_with_padded_rows() {
        let device = limits(16384, 256 << 20);
        assert_eq!(device.max_buffer_size, 256 << 20);
        let (w, h) = fitted_size(15000, 8794, &device).unwrap();
        assert!(staging_bytes(w, h) <= device.max_buffer_size);
        assert!(staging_bytes(w + 1, (w + 1) * 8794 / 15000) > device.max_buffer_size);
        assert_eq!(h, w * 8794 / 15000);
    }

    #[test]
    fn smaller_texture_limits_preserve_aspect_and_nonzero_dimensions() {
        let device = limits(8192, 1 << 30);
        assert_eq!(fitted_size(15000, 8794, &device), Some((8192, 4802)));
        assert_eq!(fitted_size(1, 9000, &device), Some((1, 8192)));
        assert_eq!(fitted_size(320, 240, &device), Some((320, 240)));
        assert_eq!(fitted_size(0, 240, &device), None);
        assert_eq!(fitted_size(1, 1, &limits(8192, 128)), None);
    }
}

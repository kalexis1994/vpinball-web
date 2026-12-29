//! A small orthographic depth buffer for background workers without a GPU.
//! Both projections share each decoded texture and the same world-space vertices.
use image::{Rgb, RgbImage, RgbaImage};
use vpw_math::{Vec2, Vec3};

pub(super) struct View {
    pub pixels: RgbImage,
    depth: Vec<f32>,
    right: Vec3,
    down: Vec3,
    eye: Vec3,
    center: Vec3,
    scale: f32,
    clip_min: Vec2,
    clip_max: Vec2,
}

impl View {
    /// Keep the cabinet hardware outside the overhead picture without
    /// removing it from the oblique projection or distorting edge UVs.
    pub fn overhead(length: f32) -> Self {
        let field = [Vec3::new(-0.5, 0., 0.), Vec3::new(0.5, length, 0.)];
        let mut view = Self::fit(330, 492, Vec3::Z, &field);
        view.clip_min = view.project(field[0]).truncate().round();
        view.clip_max = view.project(field[1]).truncate().round();
        view
    }

    /// Unlit VPX artwork can be several stops darker than the live table.
    /// Lift midtones without clipping insert lettering or raising black.
    pub fn exposure(&self) -> [u8; 256] {
        let mut total = 0_u64;
        let mut count = 0_u64;
        for (color, depth) in self.pixels.pixels().zip(&self.depth) {
            if depth.is_finite() {
                total += u64::from(color[0]) + 2 * u64::from(color[1]) + u64::from(color[2]);
                count += 4;
            }
        }
        let mean = total as f32 / count.max(1) as f32;
        let gamma = (mean / 108.).clamp(0.51, 1.);
        std::array::from_fn(|i| (255. * (i as f32 / 255.).powf(gamma)).round() as u8)
    }

    pub fn fit(width: u32, height: u32, eye: Vec3, extent: &[Vec3]) -> Self {
        // Four coverage samples per final pixel, resolved during composition.
        let (width, height) = (width * 2, height * 2);
        let eye = eye.normalize();
        let right = if eye == Vec3::Z {
            Vec3::X
        } else {
            Vec3::Z.cross(eye).normalize() * -1.
        };
        let down = eye.cross(right);
        let project = |p: Vec3| Vec2::new(p.dot(right), p.dot(down));
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = -min;
        for &point in extent {
            let p = project(point);
            min = min.min(p);
            max = max.max(p);
        }
        let size = Vec2::new(width as f32, height as f32);
        let scale = ((size - 4.) / (max - min)).min_element();
        let center = ((size - scale * (max + min)) * 0.5).extend(0.);
        Self {
            pixels: RgbImage::new(width, height),
            depth: vec![f32::NEG_INFINITY; (width * height) as usize],
            right,
            down,
            eye,
            center,
            scale,
            clip_min: Vec2::ZERO,
            clip_max: size,
        }
    }

    pub fn occupied(&self, x: u32, y: u32) -> bool {
        self.depth[(y * self.pixels.width() + x) as usize].is_finite()
    }

    pub fn world(&self, x: u32, y: u32) -> Vec3 {
        let p = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - self.center.truncate()) / self.scale;
        self.right * p.x
            + self.down * p.y
            + self.eye * self.depth[(y * self.pixels.width() + x) as usize]
    }

    pub fn project(&self, p: Vec3) -> Vec3 {
        self.center
            + Vec3::new(
                p.dot(self.right) * self.scale,
                p.dot(self.down) * self.scale,
                p.dot(self.eye),
            )
    }

    pub fn quad(&mut self, corners: [Vec3; 4], color: [u8; 3], texture: Option<&RgbaImage>) {
        let [a, b, c, d] = corners.map(|p| self.project(p));
        self.triangle([a, b, c], [Vec2::ZERO, Vec2::X, Vec2::ONE], color, texture);
        self.triangle([a, c, d], [Vec2::ZERO, Vec2::ONE, Vec2::Y], color, texture);
    }

    pub fn triangle(
        &mut self,
        [a, b, c]: [Vec3; 3],
        uv: [Vec2; 3],
        color: [u8; 3],
        texture: Option<&RgbaImage>,
    ) {
        let ab = b - a;
        let ac = c - a;
        let area = ab.truncate().perp_dot(ac.truncate());
        if area.abs() < 0.01 || !area.is_finite() {
            return;
        }
        let lo = a.min(b).min(c).truncate().max(self.clip_min);
        let hi = a.max(b).max(c).truncate().min(self.clip_max);
        let width = self.pixels.width();
        let height = self.pixels.height();
        let inv = 1. / area;
        for y in lo.y as u32..(hi.y.ceil() as u32).min(height) {
            for x in lo.x as u32..(hi.x.ceil() as u32).min(width) {
                let ap = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a.truncate();
                let u = ap.perp_dot(ac.truncate()) * inv;
                let v = ab.truncate().perp_dot(ap) * inv;
                if u < -0.00001 || v < -0.00001 || u + v > 1.00001 {
                    continue;
                }
                let depth = a.z + u * ab.z + v * ac.z;
                let current = &mut self.depth[(y * width + x) as usize];
                if depth < *current {
                    continue;
                }
                let rgb = if let Some(image) = texture {
                    let p = uv[0] + u * (uv[1] - uv[0]) + v * (uv[2] - uv[0]);
                    let sample = |s: f32, n: u32| ((s.rem_euclid(1.) * n as f32) as u32).min(n - 1);
                    let texel =
                        image.get_pixel(sample(p.x, image.width()), sample(p.y, image.height()));
                    if texel[3] < 100 {
                        continue;
                    }
                    std::array::from_fn(|i| (u16::from(texel[i]) * u16::from(color[i]) / 255) as u8)
                } else {
                    color
                };
                *current = depth;
                self.pixels.put_pixel(x, y, Rgb(rgb));
            }
        }
    }
}

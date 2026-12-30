//! Compare compatible WGSL programs without re-uploading the table or
//! changing its bind groups, camera, environment, geometry or animation.
use super::{Flashers, Lights, Offscreen, TablePipeline};
use std::mem::swap;

pub struct ShaderVariant {
    table: TablePipeline,
    lights: Lights,
    flashers: Flashers,
}

impl Offscreen {
    pub fn compile_variant(&self, material: &str, light: &str, flasher: &str) -> ShaderVariant {
        let device = &self.device;
        let table =
            TablePipeline::with_material(device, &self.queue, self.hdr, self.samples, material);
        let lights = Lights::with_shaders(device, &table, self.hdr, self.samples, material, light);
        let flashers = Flashers::with_shader(
            device,
            &self.queue,
            &table.light_frame_layout,
            self.hdr,
            self.samples,
            flasher,
        );
        ShaderVariant {
            table,
            lights,
            flashers,
        }
    }

    pub fn swap_variant(&mut self, variant: &mut ShaderVariant) {
        let active = &mut self.pipeline;
        let other = &mut variant.table;
        swap(&mut active.opaque, &mut other.opaque);
        swap(&mut active.opaque_culled, &mut other.opaque_culled);
        swap(&mut active.blended, &mut other.blended);
        swap(&mut active.dynamic_opaque, &mut other.dynamic_opaque);
        swap(&mut active.dynamic_blended, &mut other.dynamic_blended);
        swap(
            &mut active.dynamic_blended_depth,
            &mut other.dynamic_blended_depth,
        );
        swap(&mut active.dynamic_additive, &mut other.dynamic_additive);
        self.lights.swap_pipelines(&mut variant.lights);
        self.flashers.swap_pipelines(&mut variant.flashers);
        self.reflection_cache.invalidate();
    }
}

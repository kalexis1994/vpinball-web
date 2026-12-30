//! Compare compatible WGSL programs without re-uploading the table or
//! changing its bind groups, camera, environment, geometry or animation.
use super::{Flashers, Lights, TablePipeline};
use std::mem::swap;

pub struct ShaderVariant {
    table: TablePipeline,
    lights: Lights,
    flashers: Flashers,
}

impl ShaderVariant {
    pub(crate) fn compile(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hdr: wgpu::TextureFormat,
        samples: u32,
        material: &str,
        light: &str,
        flasher: &str,
    ) -> Self {
        let table = TablePipeline::with_material(device, queue, hdr, samples, material);
        let lights = Lights::with_shaders(device, &table, hdr, samples, material, light);
        let flashers = Flashers::with_shader(
            device,
            queue,
            &table.light_frame_layout,
            hdr,
            samples,
            flasher,
        );
        ShaderVariant {
            table,
            lights,
            flashers,
        }
    }

    pub(crate) fn swap_into(
        &mut self,
        active: &mut TablePipeline,
        lights: &mut Lights,
        flashers: &mut Flashers,
    ) {
        let other = &mut self.table;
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
        lights.swap_pipelines(&mut self.lights);
        flashers.swap_pipelines(&mut self.flashers);
    }
}

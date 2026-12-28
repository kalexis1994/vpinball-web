//! Visual Pinball's RenderPass sorts transparent draws across pipelines.
//! A flasher can be below a plastic, a decal or a lamp halo. Group adjacent
//! draws only after sorting so batching never changes the composition.
use super::{DynamicParts, Flashers, GpuScene, Lights, TablePipeline};
use crate::scene::Batch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Surface,
    Moving,
    MovingDepth,
    Additive,
    Light,
    Flasher,
}

struct Layer {
    source: Source,
    index: usize,
    depth: f32,
}

pub(crate) fn draw_layers(
    pass: &mut wgpu::RenderPass<'_>,
    pipeline: &TablePipeline,
    scene: &GpuScene,
    dynamic: Option<&DynamicParts>,
    lights: Option<&Lights>,
    flashers: Option<&Flashers>,
    filter: impl Fn(&Batch) -> bool,
) {
    let mut layers = Vec::new();
    for (index, batch) in scene.batches.iter().enumerate() {
        if batch.transparent && filter(batch) {
            layers.push(Layer {
                source: Source::Surface,
                index,
                depth: batch.sort_key,
            });
        }
    }
    if let Some(parts) = dynamic {
        for (index, depth, additive, depth_mask) in parts.layer_depths() {
            let source = if additive {
                Source::Additive
            } else if depth_mask {
                Source::MovingDepth
            } else {
                Source::Moving
            };
            layers.push(Layer {
                source,
                index,
                depth,
            });
        }
    }
    if let Some(lights) = lights {
        layers.extend(lights.layer_depths().map(|(index, depth)| Layer {
            source: Source::Light,
            index,
            depth,
        }));
    }
    if let Some(flashers) = flashers {
        layers.extend(flashers.layer_depths().map(|(index, depth)| Layer {
            source: Source::Flasher,
            index,
            depth,
        }));
    }
    // RenderDevice::DrawMesh uses depth bias minus world Z. Equal depths
    // preserve submission order, even when the material bindings differ.
    layers.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    for run in layers.chunk_by(|a, b| a.source == b.source) {
        let indices = run.iter().map(|layer| layer.index);
        match run[0].source {
            Source::Surface => {
                pass.set_pipeline(&pipeline.blended);
                pass.set_bind_group(0, &pipeline.frame_bind_group, &[]);
                pass.set_vertex_buffer(0, scene.vertices.slice(..));
                pass.set_index_buffer(scene.indices.slice(..), wgpu::IndexFormat::Uint32);
                let mut binding = None;
                for index in indices {
                    let batch = &scene.batches[index];
                    if binding != Some(batch.binding) {
                        pass.set_bind_group(1, &scene.bind_groups[batch.binding], &[]);
                        binding = Some(batch.binding);
                    }
                    pass.draw_indexed(
                        batch.first_index..batch.first_index + batch.index_count,
                        0,
                        0..1,
                    );
                }
            }
            Source::Moving | Source::MovingDepth | Source::Additive => {
                let shader = if run[0].source == Source::Additive {
                    &pipeline.dynamic_additive
                } else if run[0].source == Source::MovingDepth {
                    &pipeline.dynamic_blended_depth
                } else {
                    &pipeline.dynamic_blended
                };
                pass.set_pipeline(shader);
                pass.set_bind_group(0, &pipeline.frame_bind_group, &[]);
                dynamic
                    .expect("queued moving parts")
                    .draw_layers(pass, indices);
            }
            Source::Light => lights.expect("queued lights").draw_segments(
                pass,
                &pipeline.frame_bind_group,
                indices,
            ),
            Source::Flasher => flashers.expect("queued flashers").draw_layers(
                pass,
                &pipeline.light_frame_bind_group,
                indices,
            ),
        }
    }
}

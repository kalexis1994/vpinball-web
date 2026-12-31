//! Stage static geometry, textures and lighting without owning the surface.
use super::TableRenderer;
use crate::{
    cabinet::GameCabinet,
    env::EnvMap,
    scene::{GpuScene, SceneImages},
};
use vpw_table::{Scene, animation::AnimatedPart};

pub struct UploadedTable {
    pub(super) scene: Scene,
    pub(super) resources: StaticResources,
}

pub(super) struct StaticResources {
    pub(super) images: SceneImages,
    pub(super) gpu_scene: GpuScene,
    pub(super) table_env: EnvMap,
}

impl StaticResources {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        scene: &Scene,
        cabinet: Option<GameCabinet>,
    ) -> Self {
        let mut images = SceneImages::default();
        let gpu_scene =
            GpuScene::upload_with_images(device, queue, layout, scene, &mut images, cabinet);
        let table_env = EnvMap::for_table(device, queue, scene);
        Self {
            images,
            gpu_scene,
            table_env,
        }
    }
}

impl TableRenderer {
    pub(super) fn upload_static(
        &self,
        scene: &Scene,
        animated: &[AnimatedPart],
    ) -> StaticResources {
        StaticResources::new(
            &self.gpu.device,
            &self.gpu.queue,
            &self.pipeline.material_layout,
            scene,
            GameCabinet::for_table(scene, animated),
        )
    }

    /// The job owns its input and GPU handles. The calling thread keeps
    /// presenting the loading screen and never shares the script runtime.
    pub fn prepare_upload(
        &self,
        scene: Scene,
        animated: &[AnimatedPart],
    ) -> impl FnOnce() -> UploadedTable + use<> {
        let cabinet = GameCabinet::for_table(&scene, animated);
        // The VM owns the animated meshes. Retain only their texture names
        // while the worker decodes the initial pictures for the first frame.
        let pictures: std::collections::BTreeSet<_> = animated
            .iter()
            .map(|part| &part.mesh.image)
            .chain(
                scene
                    .flashers
                    .iter()
                    .flat_map(|flasher| [&flasher.state.image_a, &flasher.state.image_b]),
            )
            .filter(|name| !name.is_empty())
            .map(|name| name.to_ascii_lowercase())
            .collect();
        let device = self.gpu.device.clone();
        let queue = self.gpu.queue.clone();
        let layout = self.pipeline.material_layout.clone();
        move || {
            let mut resources = StaticResources::new(&device, &queue, &layout, &scene, cabinet);
            let images = &mut resources.images;
            for name in pictures {
                let Some(image) = scene.image(&name).filter(|image| !image.redrawn) else {
                    continue;
                };
                images.prepare_alpha(&device, &queue, Some(image));
                if !images.textures.contains_key(&image.name) {
                    crate::scene::upload_texture(&device, &queue, image, &mut images.textures);
                }
            }
            UploadedTable { scene, resources }
        }
    }
}

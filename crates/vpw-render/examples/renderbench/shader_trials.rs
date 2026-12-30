//! Each subdirectory contains a complete compatible WGSL variant. Compare
//! only the main scene timestamps, keeping submission and post costs separate.
use std::path::Path;
use vpw_render::Camera;
use vpw_render::offscreen::{Offscreen, ShaderVariant};
use vpw_render::scene::GpuScene;

pub fn load(gpu: &Offscreen, root: &Path) -> Vec<(String, ShaderVariant)> {
    let mut variants = Vec::new();
    for entry in root.read_dir().unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(
            !name.contains([',', '"', '\r', '\n']),
            "use plain CSV labels"
        );
        let read = |file: &str| std::fs::read_to_string(path.join(file)).unwrap();
        let variant = gpu.compile_variant(
            &read("material.wgsl"),
            &read("light.wgsl"),
            &read("flasher.wgsl"),
        );
        variants.push((name, variant));
    }
    variants.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(variants.len() >= 2, "at least two variants are required");
    variants
}

fn draw(gpu: &mut Offscreen, scene: &GpuScene, camera: &Camera) -> Option<f32> {
    gpu.draw_only(scene, camera, |_| true);
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    gpu.take_gpu_sample().map(|t| t.scene_ms)
}

pub fn run(
    gpu: &mut Offscreen,
    scene: &GpuScene,
    camera: &Camera,
    mut variants: Vec<(String, ShaderVariant)>,
    frames: u32,
    rounds: usize,
) {
    assert!(frames >= 12 && rounds > 0);
    println!("round,variant,sceneMs,wallMs,samples");
    for round in 0..rounds {
        // A balanced rotation spreads warm-up and GPU clock changes across variants.
        for offset in 0..variants.len() {
            let index = (round + offset) % variants.len();
            let (name, variant) = &mut variants[index];
            gpu.swap_variant(variant);
            // Discard previous asynchronous samples and warm the current pipelines.
            for _ in 0..18 {
                draw(gpu, scene, camera);
            }
            let start = std::time::Instant::now();
            let mut samples = Vec::new();
            for _ in 0..frames {
                if let Some(ms) = draw(gpu, scene, camera) {
                    samples.push(ms);
                }
            }
            let wall_ms = start.elapsed().as_secs_f64() * 1000. / f64::from(frames);
            assert!(!samples.is_empty(), "no scene timestamps for {name}");
            let scene_ms = samples.iter().sum::<f32>() / samples.len() as f32;
            println!(
                "{round},{name},{scene_ms:.6},{wall_ms:.6},{}",
                samples.len()
            );
            gpu.swap_variant(variant);
        }
    }
}

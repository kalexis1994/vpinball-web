//! Times the frame, and nothing else.
//!
//!     cargo run --release -p vpw-render --example renderbench -- table.vpb [frames] [--compare-reflection]
//!     renderbench table.vpb 96 --shader-trials path/to/variants 9
//!
//! Set VPW_REFERENCE_DIR to capture fixed ball positions before the timed run.
//!
//! A rendering change has to answer to a number, and fps in a browser
//! saturates at the display's refresh. This submits a batch of frames with no
//! read-back, waits for the queue, and divides. `VPW_BAKE`, `VPW_LIGHTS` and
//! `VPW_ENV` mean what they mean in `ballshot`, so the timed frame is the
//! frame a player actually gets.

#[path = "renderbench/shader_trials.rs"]
mod shader_trials;

fn main() {
    let mut args = std::env::args().skip(1);
    let table = args
        .next()
        .expect("usage: renderbench table.vpx|table.vpb [frames] [--compare-reflection]");
    let frames: u32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(300);

    assert!(frames > 0, "provide at least one frame");
    let mode = args.next();
    let compare = mode.as_deref() == Some("--compare-reflection");
    let trials = mode.as_deref() == Some("--shader-trials");
    let path = std::path::Path::new(&table);
    let reference_dir = std::env::var_os("VPW_REFERENCE_DIR");
    let (vpx, mut scene, profile) = vpw_table::read_path_with_profile(path, None).unwrap();
    if let Ok(path) = std::env::var("VPW_LIGHTS") {
        let text = std::fs::read_to_string(path).unwrap();
        for line in text.lines() {
            if let Some((name, level)) = line.split_once('\t') {
                for light in &mut scene.lights {
                    if light.name.eq_ignore_ascii_case(name) {
                        light.state = level.parse().unwrap_or(0.0);
                    }
                }
            }
        }
    }

    // VPW_LIT=1 turns every lamp on, which is the attract-mode worst case
    // and the frame a slow report is usually about.
    if std::env::var("VPW_LIT").is_ok() {
        for light in &mut scene.lights {
            light.state = 1.0;
        }
    }
    eprintln!(
        "{} lights in the file, {} lit",
        scene.lights.len(),
        scene.lights.iter().filter(|l| l.state > 0.0).count()
    );

    let (w, h) = (720u32, 1280u32);
    use vpw_render::offscreen::Offscreen;
    let mut gpu = if trials {
        pollster::block_on(Offscreen::with_timestamps(w, h))
    } else {
        pollster::block_on(Offscreen::new(w, h))
    }
    .unwrap();
    eprintln!("adapter: {}", gpu.adapter);
    let uploaded = gpu.upload(&scene);
    gpu.upload_lights(&scene);
    gpu.upload_flashers(&scene);
    let parts = if compare || trials || reference_dir.is_some() {
        let engine = vpw_physics::engine::Engine::with_profile(
            vpw_table::physics::build_for_game(&vpx, &scene).shapes,
            vpw_math::Vec3::new(0., 0., -1.),
            profile,
        );
        vpw_table::animation::animated_parts(&vpx, &engine)
            .into_iter()
            .filter(|p| p.mesh.visible)
            .collect()
    } else {
        Vec::new()
    };
    gpu.upload_dynamic(&scene, &parts);
    if std::env::var("VPW_BAKE").is_ok() {
        gpu.bake_gi(&scene);
    }
    if let Ok(path) = std::env::var("VPW_ENV") {
        assert!(gpu.set_environment_hdr(&std::fs::read(path).unwrap()));
    }

    let b = scene.playfield;
    let camera = vpw_render::Camera::framing(b.min, b.max, w as f32 / h as f32);

    let position = |n: u32| {
        let width = b.max.x - b.min.x;
        let x = b.min.x + width * (0.5 + 0.35 * (n as f32 * 0.12).sin());
        let y = b.min.y + (b.max.y - b.min.y) * 0.65;
        vpw_table::ball::transform(
            vpw_math::Vec3::new(x, y, 25.),
            25.,
            vpw_math::Quat::IDENTITY,
            false,
        )
    };
    if trials {
        let directory = args.next().expect("provide a directory of shader variants");
        let rounds = args
            .next()
            .map(|value| value.parse().unwrap())
            .unwrap_or(10);
        let mut references = Vec::new();
        for n in [0, 12, 38] {
            gpu.dynamic
                .as_mut()
                .unwrap()
                .set_ball_transform(&gpu.queue, 0, Some(position(n)));
            references.push((position(n), gpu.render(&uploaded, &camera)));
        }
        eprintln!(
            "Reusable light indices: {} bytes per unchanged frame",
            gpu.lights.prepared_index_bytes()
        );
        let mut variants = shader_trials::load(&gpu, std::path::Path::new(&directory));
        for (name, variant) in &mut variants {
            gpu.swap_variant(variant);
            for (ball, expected) in &references {
                gpu.dynamic
                    .as_mut()
                    .unwrap()
                    .set_ball_transform(&gpu.queue, 0, Some(*ball));
                let pixels = gpu.render(&uploaded, &camera);
                assert!(pixels == *expected, "{name} changed the reference image");
            }
            gpu.swap_variant(variant);
        }
        shader_trials::run(&mut gpu, &uploaded, &camera, variants, frames, rounds);
        return;
    }
    if let Some(dir) = reference_dir {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy();
        for n in [0, 12, 38] {
            gpu.dynamic
                .as_mut()
                .unwrap()
                .set_ball_transform(&gpu.queue, 0, Some(position(n)));
            let pixels = gpu.render(&uploaded, &camera);
            let file = dir.join(format!("{name}.{n}.png"));
            image::save_buffer(file, &pixels, w, h, image::ColorType::Rgba8).unwrap();
        }
    }
    if compare {
        assert!(
            scene.lighting.reflection_strength > 0.0,
            "this table has its reflection disabled"
        );
        let mut reference = Vec::new();
        for cache in [false, true] {
            gpu.set_reflection_cache_enabled(cache);
            for n in 0..12 {
                gpu.dynamic
                    .as_mut()
                    .unwrap()
                    .set_ball_transform(&gpu.queue, 0, Some(position(n)));
                let image = gpu.render(&uploaded, &camera);
                if cache {
                    let different = image
                        .iter()
                        .zip(&reference[n as usize])
                        .filter(|(a, b)| a != b)
                        .count();
                    assert_eq!(different, 0, "different channels at frame {n}");
                } else {
                    reference.push(image);
                }
            }
        }
        println!("12 moving-ball frames matched the reference pixel for pixel");
        for cache in [false, true, true, false] {
            gpu.set_reflection_cache_enabled(cache);
            gpu.draw_only(&uploaded, &camera, |_| true);
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let mut times = Vec::with_capacity(frames as usize);
            for n in 0..frames {
                let start = std::time::Instant::now();
                gpu.dynamic
                    .as_mut()
                    .unwrap()
                    .set_ball_transform(&gpu.queue, 0, Some(position(n)));
                gpu.draw_only(&uploaded, &camera, |_| true);
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .unwrap();
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "reflection cache {cache}: mean {:.3}, p95 {:.3} ms/frame",
                times.iter().sum::<f64>() / f64::from(frames),
                times[(times.len() * 95).div_ceil(100) - 1]
            );
        }
        return;
    }

    // Warm up: pipelines compile lazily on some drivers, and the first frame
    // pays for it.
    for _ in 0..10 {
        gpu.draw_only(&uploaded, &camera, |_| true);
    }
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());

    let t = std::time::Instant::now();
    for _ in 0..frames {
        gpu.draw_only(&uploaded, &camera, |_| true);
        // One flush per frame, as the browser does: letting hundreds queue up
        // measures how deep the driver's buffer is, not how long a frame takes.
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let total = t.elapsed();
    println!(
        "{frames} frames in {:.1?}  ->  {:.3} ms/frame",
        total,
        total.as_secs_f64() * 1000.0 / f64::from(frames)
    );
}

//! Replay the APK's Rust path on desktop Vulkan. Simulation time advances
//! at the requested cadence. Wall time and GPU queries measure the host PC.
use super::*;
use std::time::Instant;
mod gameplay;

fn milliseconds(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn distribution(mut values: Vec<f64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_by(f64::total_cmp);
    let percentile = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
    json!({"samples":values.len(),"p50":percentile(50),"p95":percentile(95),"max":percentile(100)})
}

#[test]
fn nearest_rank_includes_long_frames() {
    let samples = distribution(vec![10., 1., 2., 3., 4.]);
    assert_eq!(samples["p50"], 3.);
    assert_eq!(samples["p95"], 10.);
    assert_eq!(distribution(vec![]), Value::Null);
}

/// Compare one missed callback burst with the browser's existing clock.
/// Replay after collecting normal timings so it cannot bias the percentiles.
fn replay_stall(app: &mut Application, audio: &mut [f32]) -> Value {
    let mut timestamp = app.last_ms.unwrap();
    let mut web = vpw_physics::FixedStep::default();
    let mut bounded = vpw_physics::FixedStep::default();
    let mut native_ticks = Vec::new();
    let mut web_ticks = Vec::new();
    let mut bounded_ticks = Vec::new();
    let delays = [100, 17, 16, 17];
    for delta_ms in delays {
        timestamp += delta_ms;
        let samples = app.frame(timestamp, audio).unwrap();
        let ticks = app.session.as_mut().unwrap().game.take_profile().ticks;
        assert_eq!(samples, ticks as usize * SAMPLES_PER_MS);
        native_ticks.push(ticks);
        let seconds = delta_ms as f64 / 1000.;
        web_ticks.push(web.advance(seconds));
        bounded_ticks.push(bounded.advance_bounded(seconds, MAX_TICKS as u32));
    }
    assert_eq!(bounded_ticks.iter().sum::<u32>(), 150);
    assert_eq!(native_ticks, [50, 50, 33, 17]);
    json!({"elapsedMs":delays,"nativeTicks":native_ticks,"webClockTicks":web_ticks,
        "boundedClockTicks":bounded_ticks})
}

#[test]
#[ignore = "Set WGPU_BACKEND=vulkan and VPW_ANDROID_TABLE to a ROM-based VPB"]
fn profile_mobile_workload() {
    assert_eq!(std::env::var("WGPU_BACKEND").unwrap(), "vulkan");
    let source = PathBuf::from(std::env::var_os("VPW_ANDROID_TABLE").unwrap());
    let storage = storage_with_scripts();
    let directory = storage.0.join("tables");
    fs::create_dir(&directory).unwrap();
    // Exclude network access, the document picker and the import checksum.
    let local = directory.join(source.file_name().unwrap());
    fs::copy(&source, &local).unwrap();
    let field = {
        let (table, _, _) = vpw_table::ParsedTable::from_path(&local)
            .unwrap()
            .into_physics();
        let data = &table.gamedata;
        [data.left, data.top, data.right, data.bottom]
    };
    let hz = std::env::var("VPW_MOBILE_HZ")
        .unwrap_or_else(|_| "60".into())
        .parse::<u64>()
        .unwrap();
    assert!(matches!(hz, 60 | 120));
    for (width, height) in [(720, 1560), (1080, 2340), (1440, 3120)] {
        let renderer = pollster::block_on(TableRenderer::new_scaled(
            Window::hidden(width, height),
            width,
            height,
            resolution::initial_scale(Graphics::MEDIUM, width as f32 / 360.),
        ))
        .unwrap();
        assert_eq!(renderer.scene_size(), (612, 1326));
        let mut app = Application::new(renderer, storage.0.clone(), 360., 780.).unwrap();
        assert_eq!(app.renderer.graphics(), Graphics::MEDIUM);
        app.renderer.set_performance_monitor(true);
        let mut audio = [0.; MAX_TICKS * SAMPLES_PER_MS];
        app.frame(1000, &mut audio).unwrap();
        let loading = launch(&mut app, 1100, &mut audio);
        assert!(app.session.as_ref().unwrap().game.machine().is_running());
        gameplay::start(&mut app, &mut audio, hz);
        app.resolution.interrupt();
        app.stats_ms = 15200;

        let mut physics = Vec::new();
        let mut board = Vec::new();
        let mut scripts = Vec::new();
        let mut wall = Vec::new();
        let mut gpu = Vec::new();
        let mut scene = Vec::new();
        let mut post = Vec::new();
        let mut step = Vec::new();
        let mut sync = Vec::new();
        let mut previous_active = false;
        let mut served = false;
        let mut elapsed_frames = 0;
        for i in 1..=25 * hz {
            elapsed_frames = i;
            let timestamp = 15200 + i * 1000 / hz;
            let start = Instant::now();
            gameplay::controls(&mut app, i, hz, served);
            app.frame(timestamp, &mut audio).unwrap();
            let frame_ms = milliseconds(start);
            let sample = app.renderer.take_gpu_sample();
            let session = app.session.as_mut().unwrap();
            let profile = session.game.take_profile();
            let elapsed_ms = i * 1000 / hz - (i - 1) * 1000 / hz;
            assert_eq!(profile.ticks, elapsed_ms, "Frame {i} at {hz} Hz");
            let active = gameplay::active(session, field);
            served |= active;
            let consecutive = previous_active && active;
            previous_active = active;
            if !consecutive || i <= hz {
                continue;
            }
            physics.push(profile.physics_ns as f64 / 1e6);
            board.push(profile.board_ns as f64 / 1e6);
            scripts.push((profile.events_ns + profile.timers_ns) as f64 / 1e6);
            wall.push(frame_ms);
            if let Some(times) = sample {
                gpu.push(f64::from(times.total_ms));
                scene.push(f64::from(times.scene_ms));
                post.push(f64::from(times.post_ms));
            }
            if app.stats_ms == timestamp {
                let stats = &app.ui.state.model.stats;
                step.push(stats["stepMs"].as_f64().unwrap());
                sync.push(stats["syncMs"].as_f64().unwrap());
            }
            if wall.len() >= 4 * hz as usize {
                break;
            }
        }
        assert_eq!(app.ui.state.screen, Screen::Game);
        assert!(app.session.as_ref().unwrap().game.machine().is_running());
        assert!(
            wall.len() >= hz as usize,
            "Only {} active frames at {width}x{height}. {}",
            wall.len(),
            gameplay::diagnostic(app.session.as_ref().unwrap())
        );
        let game = gameplay::diagnostic(app.session.as_ref().unwrap());
        let stall = replay_stall(&mut app, &mut audio);
        let report = json!({
            "table":source.file_name().unwrap().to_string_lossy(),
            "game":game,"stall":stall,
            "surface":[width,height],"scene":app.renderer.scene_size(),"msaa":app.renderer.samples(),
            "simulationHz":hz,"openMs":loading.open_ms,"firstFrameMs":loading.first_frame_ms,"elapsedFrames":elapsed_frames,
            "loadingCallbacks":loading.callbacks,"longestLoadingCallMs":loading.longest_call_ms,
            "physicsMs":distribution(physics),"romMs":distribution(board),"eventsTimersMs":distribution(scripts),
            "frameCallMs":distribution(wall),"gpuMs":distribution(gpu),
            "gpuSceneMs":distribution(scene),"gpuPostMs":distribution(post),
            "stepWithAudioMs":distribution(step),"syncMs":distribution(sync)
        });
        println!("VPW_MOBILE {report}");
    }
}

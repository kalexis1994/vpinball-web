use super::*;
use image::ImageFormat;
use std::io::Cursor;

fn record(bytes: &mut Vec<u8>, path: &str, data: &[u8]) {
    bytes.extend_from_slice(&(path.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(path.as_bytes());
    bytes.extend_from_slice(data);
}

#[test]
fn stock_faces_have_native_metrics_and_work_without_a_project() {
    let display = FlexDmd::new();
    for (name, height) in [
        ("4by5", 6),
        ("5by7", 8),
        ("6by12", 13),
        ("7by5", 6),
        ("7by13", 14),
        ("12by24", 25),
        ("14by26", 27),
    ] {
        let path = format!("FlexDMD.Resources.udmd-f{name}.fnt");
        let font = display.resolve_font((path, 0xffffff, 0, 0)).unwrap();
        assert_eq!(font.measure("AB")[1], height);
        let mut image = RgbaImage::new(128, 32);
        font.draw(&mut image, "TEST", [0, 0, 128, 32]);
        assert!(image.pixels().filter(|p| p[0] > 0).count() > 10);
    }
}

fn numbered_scene(id: &str, replace: bool) -> Vec<Value> {
    vec![
        Value::str(id),
        Value::Bool(replace),
        Value::str(""),
        Value::str("TOP"),
        Value::Long(15),
        Value::Long(-1),
        Value::str("BOTTOM"),
        Value::Long(10),
        Value::Long(-1),
        Value::Long(14),
        Value::Long(500),
        Value::Long(14),
    ]
}
#[test]
fn nested_controller_modifies_only_the_active_scene_and_obeys_the_simulation_clock() {
    let d = FlexDmd::new();
    let u = d.get("NewUltraDMD", &[]).unwrap().to_object().unwrap();
    u.get("Init", &[]).unwrap();
    let busy = || u.get("IsRendering", &[]).unwrap().to_bool().unwrap();
    for id in ["first", "skip", "last"] {
        u.get("DisplayScene00ExWithId", &numbered_scene(id, false))
            .unwrap();
    }
    assert!(busy());
    d.render(100).unwrap();
    u.get("CancelRenderingWithId", &[Value::str("skip")])
        .unwrap();
    u.get(
        "ModifyScene00Ex",
        &[
            Value::str("first"),
            Value::str("SCORE"),
            Value::str("10"),
            Value::Long(900),
        ],
    )
    .unwrap();
    assert_eq!(d.stats()["labels"], serde_json::json!(["SCORE", "10"]));
    assert_eq!(d.render(999), d.render(999));
    assert_eq!(d.stats()["scene"], "first");
    d.render(1000).unwrap();
    assert_eq!(d.stats()["scene"], "last");
    d.render(1500).unwrap();
    assert!(!busy());
    u.get("Uninit", &[]).unwrap();
    assert!(d.render(2000).is_none());
}

#[test]
fn script_environment_limits_preferences_and_resolves_companion_video() {
    let d = FlexDmd::new();
    let mut media = vec![];
    record(&mut media, "Demo.UltraDMD/start.wmv.webm", b"clip");
    assert!(d.load_media(media));
    let files = d
        .script_environment("scripting.filesystemobject")
        .to_object()
        .unwrap();
    let root = files
        .get("GetAbsolutePathName", &[Value::str(".")])
        .unwrap();
    let path = Value::str(format!(r"{}\Demo.UltraDMD", root.to_str().unwrap()));
    assert!(
        files
            .get("FolderExists", std::slice::from_ref(&path))
            .unwrap()
            .to_bool()
            .unwrap()
    );
    assert!(
        !files
            .get("FolderExists", &[Value::str("Demo")])
            .unwrap()
            .to_bool()
            .unwrap()
    );

    let shell = d.script_environment("wscript.shell").to_object().unwrap();
    let key = Value::str(r"HKCU\Software\UltraDMD\color");
    shell
        .get(
            "RegWrite",
            &[key.clone(), Value::str("Blue"), Value::str("REG_SZ")],
        )
        .unwrap();
    assert_eq!(
        shell
            .get("RegRead", &[key])
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "Blue"
    );
    assert_eq!(d.color.get(), 0xff0000);
    assert!(shell.get("Run", &[]).is_err());
    assert!(shell.get("RegRead", &[Value::str(r"HKCU\Other")]).is_err());

    d.set("ProjectFolder", &[], path, false).unwrap();
    let video = d
        .get("NewVideo", &[Value::str("v"), Value::str("START.WMV")])
        .unwrap();
    d.stage.get("AddActor", &[video]).unwrap();
    d.set("Run", &[], Value::Bool(true), false).unwrap();
    d.render(0).unwrap();
    assert!(d.has_videos());
    let id = d.video_requests()[0]["id"].as_u64().unwrap() as u32;
    assert_eq!(d.video_bytes(id).unwrap(), b"clip");
}

#[test]
fn external_video_rejects_invalid_frames_and_retired_actors() {
    let d = FlexDmd::new();
    let mut files = vec![];
    record(&mut files, "Example.FlexDMD/movie.mp4", b"source");
    assert!(d.load_media(files));
    d.set(
        "ProjectFolder",
        &[],
        Value::str(".\\Example.FlexDMD"),
        false,
    )
    .unwrap();
    d.set("Run", &[], Value::Bool(true), false).unwrap();
    let movie = d
        .get("NewVideo", &[Value::str("v"), Value::str("movie.mp4")])
        .unwrap();
    d.stage
        .get("AddActor", std::slice::from_ref(&movie))
        .unwrap();
    let actor = movie.to_object().unwrap();
    d.render(0).unwrap();
    let id = d.video_requests()[0]["id"].as_u64().unwrap() as u32;
    assert_eq!(d.video_bytes(id).unwrap(), b"source");
    assert!(!d.video_frame(id, 1, 1, 2., vec![0; 3]));
    assert!(d.video_frame(id, 1, 1, 2., vec![255; 4]));
    assert_eq!(d.render(100).unwrap()[(0, 0)][0], 255);
    actor.get("Seek", &[Value::Double(1.25)]).unwrap();
    actor.set("Paused", &[], Value::Bool(true), false).unwrap();
    d.render(1500).unwrap();
    assert_eq!(d.video_requests()[0]["seconds"], 1.25);
    actor.set("Paused", &[], Value::Bool(false), false).unwrap();
    actor
        .set("PlaySpeed", &[], Value::Double(2.), false)
        .unwrap();
    d.render(2000).unwrap();
    assert_eq!(d.video_requests()[0]["seconds"], 0.25);
    d.stage.get("RemoveAll", &[]).unwrap();
    d.render(2200).unwrap();
    assert!(!d.video_frame(id, 1, 1, 2., vec![255; 4]));
    assert!(d.video_requests().is_empty());
}

#[test]
fn scoreboard_refresh_preserves_the_video_and_resolves_windows_project_paths() {
    let d = FlexDmd::new();
    let mut files = vec![];
    record(&mut files, "Demo.UltraDMD/Clips/score.mp4", b"video");
    assert!(d.load_media(files));
    let u = d.ultra_object().unwrap().to_object().unwrap();
    u.get("Init", &[]).unwrap();
    u.get(
        "SetProjectFolder",
        &[Value::str(r"C:\Tables\Demo.UltraDMD\Clips\")],
    )
    .unwrap();
    u.get(
        "SetScoreboardBackgroundImage",
        &[Value::str("Score.mp4"), Value::Long(15), Value::Long(8)],
    )
    .unwrap();
    for (time, score) in [(0, 100), (200, 200)] {
        u.get(
            "DisplayScoreboard",
            &[
                Value::Long(1),
                Value::Long(1),
                Value::Long(score),
                Value::Long(0),
                Value::Long(0),
                Value::Long(0),
                Value::str("BALL 1"),
                Value::str(""),
            ],
        )
        .unwrap();
        d.render(time).unwrap();
        let requests = d.video_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["id"], 1);
        assert_eq!(requests[0]["seconds"], time as f64 / 1000.);
        assert_eq!(d.stats()["labels"][0], score.to_string());
    }
}

#[test]
fn fade_duration_precedes_the_hold_and_scroll_exit() {
    let d = FlexDmd::new();
    let u = d.ultra_object().unwrap().to_object().unwrap();
    u.get("Init", &[]).unwrap();
    u.get(
        "DisplayScene00Ex",
        &[
            Value::str(""),
            Value::str("TEST"),
            Value::Long(15),
            Value::Long(-1),
            Value::str(""),
            Value::Long(15),
            Value::Long(-1),
            Value::Long(0),
            Value::Long(250),
            Value::Long(8),
        ],
    )
    .unwrap();
    let intensity = |time| {
        d.render(time)
            .unwrap()
            .pixels()
            .map(|p| u32::from(p[0]))
            .sum::<u32>()
    };
    assert_eq!(intensity(0), 0);
    let mid = intensity(250);
    let peak = intensity(500);
    assert!(mid > 0 && peak > mid);
    assert_eq!(intensity(749), peak);
    assert!(intensity(825) < peak);
    assert_eq!(intensity(875), 0);
    assert!(!u.get("IsRendering", &[]).unwrap().to_bool().unwrap());
}

#[test]
fn marquee_and_scrolling_credits_enter_the_display_then_clear() {
    let d = FlexDmd::new();
    let u = d.ultra_object().unwrap().to_object().unwrap();
    u.get("Init", &[]).unwrap();
    u.get(
        "DisplayScene01",
        &[
            Value::str("title"),
            Value::str(""),
            Value::str("TEST"),
            Value::Long(15),
            Value::Long(-1),
            Value::Long(14),
            Value::Long(3000),
            Value::Long(14),
        ],
    )
    .unwrap();
    u.get(
        "ScrollingCredits",
        &[
            Value::str(""),
            Value::str("FIRST|LAST"),
            Value::Long(15),
            Value::Long(14),
            Value::Long(4000),
            Value::Long(14),
        ],
    )
    .unwrap();
    let lit = |time| d.render(time).unwrap().pixels().any(|p| p[0] > 0);
    assert!(!lit(0));
    assert!(lit(1000));
    assert!(!lit(3000));
    assert!(lit(4800));
    assert_eq!(d.stats()["labels"][0], "FIRST\nLAST");
    u.get("CancelRendering", &[]).unwrap();
    assert!(!lit(4801));
}

#[test]
fn registered_image_sequence_holds_the_last_frame_without_looping() {
    let d = FlexDmd::new();
    let mut files = vec![];
    for (name, color) in [("a.png", 0x0000ff), ("b.png", 0x00ff00)] {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(1, 1, rgb(color))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        record(&mut files, name, png.get_ref());
    }
    assert!(d.load_media(files));
    let u = d.ultra_object().unwrap().to_object().unwrap();
    u.get("Init", &[]).unwrap();
    let id = u
        .get(
            "CreateAnimationFromImages",
            &[
                Value::Long(10),
                Value::Bool(false),
                Value::str("a.png,b.png"),
            ],
        )
        .unwrap();
    u.get(
        "DisplayScene00",
        &[
            id,
            Value::str(""),
            Value::Long(15),
            Value::str(""),
            Value::Long(15),
            Value::Long(14),
            Value::Long(-1),
            Value::Long(14),
        ],
    )
    .unwrap();
    for (ms, color) in [(0, 0xff), (99, 0xff), (100, 0xff00), (425, 0xff00)] {
        assert_eq!(d.render(ms).unwrap()[(0, 0)], rgb(color));
    }
}

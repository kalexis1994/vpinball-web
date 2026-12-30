use super::*;
use image::{Delay, Frame, codecs::gif::GifEncoder};
use std::io::Cursor;

fn record(data: &mut Vec<u8>, path: &str, file: &[u8]) {
    data.extend_from_slice(&(path.len() as u16).to_le_bytes());
    data.extend_from_slice(&(file.len() as u32).to_le_bytes());
    data.extend_from_slice(path.as_bytes());
    data.extend_from_slice(file);
}
fn display() -> FlexDmd {
    let d = FlexDmd::default();
    d.set("Run", &[], Value::Bool(true), false).unwrap();
    d.set("Color", &[], Value::Long(0x102cff), false).unwrap();
    d.set(
        "ProjectFolder",
        &[],
        Value::str(".\\Example.FlexDMD\\"),
        false,
    )
    .unwrap();
    d
}

#[test]
fn gif_timing_follows_the_stage_clock_and_missing_media_returns_nothing() {
    let d = display();
    let mut gif = vec![];
    {
        let mut encoder = GifEncoder::new(&mut gif);
        for (color, ms) in [(0xffffff, 100), (0, 200)] {
            let image = RgbaImage::from_pixel(1, 1, rgb(color));
            encoder
                .encode_frame(Frame::from_parts(
                    image,
                    0,
                    0,
                    Delay::from_numer_denom_ms(ms, 1),
                ))
                .unwrap();
        }
    }
    let mut data = vec![];
    record(&mut data, "example.flexdmd/Intro/First.gif", &gif);
    assert!(d.load_media(data));
    d.set(
        "ProjectFolder",
        &[],
        Value::str(".\\EXAMPLE.FlexDMD\\"),
        false,
    )
    .unwrap();
    assert!(matches!(
        d.get(
            "NewVideo",
            &[Value::str("missing"), Value::str("missing.gif")]
        ),
        Ok(Value::Nothing)
    ));
    let actor = d
        .get(
            "NewVideo",
            &[Value::str("start"), Value::str("intro\\first.GIF")],
        )
        .unwrap();
    d.stage.get("AddActor", &[actor]).unwrap();
    for (time, color) in [
        (500, 0x102cff),
        (599, 0x102cff),
        (600, 0),
        (600, 0),
        (800, 0x102cff),
    ] {
        assert_eq!(d.render(time).unwrap()[(0, 0)], rgb(color));
    }
}

#[test]
fn bitmap_labels_use_relative_pages_metrics_and_typed_group_lookup() {
    let d = display();
    let mut data = vec![];
    let mut png = Cursor::new(Vec::new());
    RgbaImage::from_pixel(1, 1, rgb(0xffffff))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    record(&mut data, "example.flexdmd/fonts/page.png", png.get_ref());
    record(&mut data,"example.flexdmd/fonts/score.fnt",b"common lineHeight=3\npage id=0 file=\"page.png\"\nchar id=49 x=0 y=0 width=1 height=1 xoffset=1 yoffset=0 xadvance=2");
    assert!(d.load_media(data));
    d.set(
        "ProjectFolder",
        &[],
        Value::str(".\\Example.FlexDMD\\"),
        false,
    )
    .unwrap();
    let font = d
        .get(
            "NewFont",
            &[
                Value::str("fonts\\score.fnt"),
                Value::Long(0xffffff),
                Value::Long(0),
                Value::Long(0),
            ],
        )
        .unwrap();
    let label = d
        .get("NewLabel", &[Value::str("points"), font, Value::str("11")])
        .unwrap();
    let group = d.get("NewGroup", &[Value::str("score")]).unwrap();
    let scene = group.to_object().unwrap();
    assert_eq!(scene.type_name(), "Object");
    scene.get("AddActor", &[label]).unwrap();
    d.stage
        .get("AddActor", std::slice::from_ref(&group))
        .unwrap();
    assert!(scene.get("AddActor", &[group]).is_err());
    let points = d
        .stage
        .get("GetLabel", &[Value::str("points")])
        .unwrap()
        .to_object()
        .unwrap();
    assert!(matches!(
        d.stage.get("GetVideo", &[Value::str("points")]),
        Ok(Value::Nothing)
    ));
    points
        .get(
            "SetAlignedPosition",
            &[Value::Long(64), Value::Long(2), Value::Long(1)],
        )
        .unwrap();
    let image = d.render(0).unwrap();
    assert_eq!(d.stats()["labels"][0], "11");
    assert_eq!(image[(63, 2)], rgb(0x102cff));
    assert_eq!(image[(65, 2)], rgb(0x102cff));
    points.set("Text", &[], Value::str("1"), false).unwrap();
    assert_eq!(d.render(0).unwrap()[(65, 2)], rgb(0));
}

#[test]
fn locks_and_repeated_visibility_actions_respect_simulation_time() {
    let d = display();
    let frame = d.get("NewFrame", &[Value::str("box")]).unwrap();
    let actor = frame.to_object().unwrap();
    actor
        .get(
            "SetBounds",
            &[
                Value::Long(0),
                Value::Long(0),
                Value::Long(10),
                Value::Long(10),
            ],
        )
        .unwrap();
    let factory = actor
        .get("ActionFactory", &[])
        .unwrap()
        .to_object()
        .unwrap();
    let seq = factory.get("Sequence", &[]).unwrap();
    for on in [true, false] {
        for action in [
            factory.get("Show", &[Value::Bool(on)]),
            factory.get("Wait", &[Value::Double(0.1)]),
        ] {
            seq.to_object()
                .unwrap()
                .get("Add", &[action.unwrap()])
                .unwrap();
        }
    }
    actor
        .get(
            "AddAction",
            &[factory.get("Repeat", &[seq, Value::Long(2)]).unwrap()],
        )
        .unwrap();
    d.get("LockRenderThread", &[]).unwrap();
    d.stage.get("AddActor", &[frame]).unwrap();
    assert!(d.render(0).is_none());
    d.get("UnlockRenderThread", &[]).unwrap();
    for (ms, lit) in [(0, true), (125, false), (225, true), (450, false)] {
        let image = d.render(ms).unwrap();
        assert_eq!(image[(0, 0)] != rgb(0), lit);
        assert_eq!(image[(5, 5)], rgb(0));
    }
}

#[test]
fn truncated_media_and_parent_paths_are_rejected() {
    let d = display();
    assert!(!d.load_media(vec![1, 2, 3]));
    let mut data = vec![];
    record(&mut data, "example.flexdmd/../file.png", &[1]);
    assert!(!d.load_media(data));
}

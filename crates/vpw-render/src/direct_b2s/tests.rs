use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, Rgba};
use std::io::Cursor;

fn picture(w: u32, h: u32, value: u8) -> String {
    let img = RgbaImage::from_pixel(w, h, Rgba([value, 10, 20, 255]));
    let mut bytes = Cursor::new(Vec::new());
    img.write_to(&mut bytes, ImageFormat::Png).unwrap();
    STANDARD.encode(bytes.into_inner())
}

#[test]
fn loads_reels_and_tracks_selected_lamps_and_partial_rotations() {
    let faces = (0..10)
        .map(|digit| {
            format!(
                r#"<Image Name="EMR_T_{digit}" Image="{}"/>"#,
                picture(2, 4, digit)
            )
        })
        .collect::<String>();
    let xml = format!(
        r#"<DirectB2SData>
        <Scores><Score ID="1" B2SPlayerNo="1" Digits="2" Spacing="2" Width="5" Height="4" ReelType="EMR_T_0"/></Scores>
        <Reels><Images>{faces}</Images></Reels>
        <Illumination><Bulb B2SID="32" B2SValue="2" LocX="6" Width="1" Height="1" Image="{}"/></Illumination>
        <Images><BackglassImage Value="{}"/></Images>
        </DirectB2SData>"#,
        picture(1, 1, 255),
        picture(8, 5, 80)
    );
    let mut glass = Backglass::external(xml.as_bytes()).unwrap();
    let mut signals = Signals::default();
    signals.players.insert(1, 39);
    signals.data.insert(32, 1);
    assert!(glass.update(&signals, 0));
    assert_eq!(glass.image()[(0, 0)][0], 3);
    assert_eq!(glass.image()[(2, 0)][0], 80);
    assert_eq!(glass.image()[(3, 0)][0], 9);
    assert_eq!(glass.image()[(6, 0)][0], 80);
    assert!(!glass.update(&signals, 1));
    signals.reel_steps = Some([0, 0, 60, 190, 0]);
    assert!(glass.update(&signals, 2));
    assert_eq!(glass.dirty(), &[[3, 0, 2, 4]]);
    assert_eq!(glass.image()[(3, 1)][0], 9);
    assert_eq!(glass.image()[(3, 2)][0], 0);
    signals.data.insert(32, 2);
    assert!(glass.update(&signals, 3));
    assert_eq!(glass.image()[(6, 0)][0], 255);
    assert_eq!(glass.image()[(3, 2)][0], 0);
}

#[test]
fn startup_follows_simulation_time_and_latches_the_lit_overlay() {
    let xml = format!(
        r#"<DirectB2SData>
        <Animations><Animation StartAnimationAtBackglassStartup="1" Interval="20" Loops="1" LightsStateAtAnimationEnd="2">
        <AnimationStep On="sign" WaitLoopsAfterOn="1" Off="sign" WaitLoopsAfterOff="1"/></Animation></Animations>
        <Illumination><Bulb Name="sign" Width="1" Height="1" Image="{}"/></Illumination>
        <Images><BackglassImage Value="{}"/></Images></DirectB2SData>"#,
        picture(1, 1, 255),
        picture(1, 1, 0)
    );
    let mut glass = Backglass::external(xml.as_bytes()).unwrap();
    let signals = Signals::default();
    for (ms, expected) in [(0, 255), (19, 255), (20, 0), (39, 0), (40, 255), (60, 255)] {
        glass.update(&signals, ms);
        assert_eq!(glass.image()[(0, 0)][0], expected);
    }
}

#[test]
#[ignore = "requires VPW_WHOA_NELLIE_BACKGLASS"]
fn whoa_nellie_has_four_score_reels_one_credit_reel_and_twelve_lamps() {
    let bytes = std::fs::read(std::env::var_os("VPW_WHOA_NELLIE_BACKGLASS").unwrap()).unwrap();
    let mut glass = Backglass::external(&bytes).unwrap();
    assert_eq!(glass.reels.len(), 5);
    assert_eq!(glass.bulbs.len(), 12);
    assert_eq!(glass.animations.len(), 2);
    let mut signals = Signals::default();
    signals.displays.insert(1, 124);
    signals.data.insert(29, 2);
    signals.data.insert(32, 3);
    glass.update(&signals, 45000);
    assert_eq!(
        glass
            .reels
            .iter()
            .map(|r| r.last.unwrap().0)
            .collect::<Vec<_>>(),
        [0, 1, 2, 4, 2]
    );
    assert!(
        glass
            .bulbs
            .iter()
            .zip(&glass.lights)
            .any(|(b, on)| b.id == 32 && b.value == 3 && *on)
    );
}

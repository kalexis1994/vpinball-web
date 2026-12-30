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
fn segment_windows_share_numbering_and_follow_rom_and_script_changes() {
    let xml = format!(
        r#"<DirectB2SData><Scores>
    <Score ID="1" Parent="DMD" ReelType="LED7" Digits="2" B2SStartDigit="50"/>
    <Score ID="2" Parent="Backglass" ReelType="Dream7LED10" Digits="2" Width="64" Height="56" ReelLitColor="255.69.0" Shear="20" Glow="800"/>
    <Score ID="3" Parent="Backglass" ReelType="RenderedLED14" B2SStartDigit="12" Digits="1" LocX="65" Width="32" Height="56"/>
    </Scores><Illumination><Bulb RomID="3" RomIDType="2" RomInverted="1" Width="1" Height="1" Image="{}"/></Illumination>
    <Images><BackglassImage Value="{}"/></Images></DirectB2SData>"#,
        picture(1, 1, 240),
        picture(96, 56, 0)
    );
    let mut glass = Backglass::external(xml.as_bytes()).unwrap();
    assert_eq!(glass.leds.len(), 2);
    assert_eq!(glass.layout.windows[1].first, 3);
    assert_eq!(glass.layout.windows[2].first, 12);
    let mut state = Signals::default();
    state.outputs.insert((2, 3), false);
    state.segments = vec![0; 12];
    assert!(glass.update(&state, 0));
    assert_eq!(glass.image()[(0, 0)][0], 240);
    state.segments[2] = 0x300;
    assert!(glass.update(&state, 1));
    assert_eq!(glass.dirty(), &[[0, 0, 32, 56]]);
    let lit = glass.image().clone();
    assert!(lit.pixels().filter(|p| p[0] > 150).count() > 20);
    state
        .digits
        .insert(3, vpw_table::backglass::Digit::Character('1', false));
    assert!(!glass.update(&state, 2));
    state
        .digits
        .insert(12, vpw_table::backglass::Digit::Character('A', true));
    assert!(glass.update(&state, 3));
    assert_eq!(glass.dirty(), &[[64, 0, 32, 56]]);
    state.outputs.insert((2, 3), true);
    assert!(glass.update(&state, 4));
    assert_eq!(glass.image()[(0, 0)][0], 0);
    assert!(!glass.update(&state, 5));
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
#[ignore = "requires VPW_PINBOT_PACKAGE"]
fn pin_bot_has_six_dream7_displays_and_fourteen_rom_outputs() {
    let bytes = std::fs::read(std::env::var_os("VPW_PINBOT_PACKAGE").unwrap()).unwrap();
    let companion = vpw_table::embedded_backglass(&bytes).unwrap().unwrap();
    drop(bytes);
    let mut glass = Backglass::external(&companion).unwrap();
    assert_eq!(glass.leds.len(), 6);
    assert_eq!(glass.layout.outputs.len(), 14);
    let windows: Vec<_> = glass
        .layout
        .windows
        .iter()
        .map(|w| (w.first, w.digits, w.segments))
        .collect();
    assert_eq!(
        windows,
        [
            (1, 7, 14),
            (8, 7, 14),
            (15, 7, 10),
            (22, 7, 10),
            (29, 2, 10),
            (31, 2, 10)
        ]
    );
    let mut signals = Signals {
        segments: vec![0; 32],
        ..Default::default()
    };
    glass.update(&signals, 0);
    signals.segments.fill(0x7f);
    assert!(glass.update(&signals, 0));
    assert_eq!(glass.dirty().len(), 32);
    assert!(!glass.update(&signals, 0));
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

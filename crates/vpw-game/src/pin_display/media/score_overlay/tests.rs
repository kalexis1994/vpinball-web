use super::*;

const BACKGLASS: &str = "2,Backglass,,,0,ForceBack,,\n14,Overlay,,,0,ForceBack,,\"2,0,0,100,100\"";

fn pack(extra: &str, displays: &str, option: &str) -> Media {
    let mut media = Media::default();
    let screens = format!("{BACKGLASS}\n{extra}");
    media.configure_volume("", &screens);
    media.configure_score(displays, &screens, option);
    media
}

#[test]
fn explicit_display_overrides_custom_position_and_filters_other_targets() {
    let entries = r#"[
        {"Target":"Topper","W":100,"H":10},
        {"Source":"other","W":100,"H":10},
        {"X":-10,"W":100,"H":10},
        {"X":1700,"Y":850,"W":960,"H":270},
        {"Target":"BACKGLASS","Source":"ctrl://default/display","X":480,"Y":540,"W":960,"H":270}
    ]"#;
    for doc in [entries.to_owned(), format!(r#"{{"Displays":{entries}}}"#)] {
        let media = pack("1,DMD,,,0,ForceOn,,\"2,25,75,50,25\"", &doc, "");
        assert_eq!(media.score_window(), Some([0.25, 0.5, 0.5, 0.25]));
    }
}

#[test]
fn custom_position_uses_backglass_coordinates_below_a_separate_topper() {
    let media = pack(
        "0,Topper,,,0,ForceOn,,\n1,DMD,,,0,ForceOn,,\"2,25,25,50,25\"",
        "",
        "",
    );
    assert_eq!(media.score_window(), Some([0.25, 0.5, 0.5, 1. / 6.]));
}

fn artwork() -> Vec<u8> {
    let mut rgba = vec![255; 480 * 270 * 4];
    for (x, y, w, h) in [(160, 10, 160, 40), (50, 60, 380, 135), (160, 210, 160, 45)] {
        for row in y..y + h {
            for col in x..x + w {
                rgba[(row * 480 + col) * 4 + 3] = 0;
            }
        }
    }
    rgba
}

#[test]
fn a_legacy_dmd_window_skips_the_topper_and_expires_when_the_overlay_changes() {
    let mut media = pack(
        "12,Topper,,,0,ForceOn,,\"2,32,2,36,20\"",
        "",
        "DMD and Topper on BG",
    );
    media.inspect_overlay(14, &artwork());
    assert_eq!(
        media.score_window(),
        Some([1. / 3., 210. / 270., 1. / 3., 45. / 270.])
    );
    media.channel(14).unwrap().stop();
    assert_eq!(media.score_window(), None);
}

#[test]
fn missing_or_disabled_dmd_does_not_steal_an_artwork_opening() {
    for (screens, option) in [
        ("", "Topper on BG No DMD"),
        ("", "Topper on BG DMD Separate"),
        ("", "Default"),
        ("1,DMD,,,0,off,,", "DMD on BG"),
    ] {
        let mut media = pack(screens, "", option);
        media.inspect_overlay(14, &artwork());
        assert_eq!(media.score_window(), None);
    }
    let mut media = pack("", "", "DMD on BG");
    media.inspect_overlay(14, &vec![0; 480 * 270 * 4]);
    assert_eq!(media.score_window(), None);
}

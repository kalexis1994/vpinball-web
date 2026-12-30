use std::rc::Rc;
use vpin::vpx::VPX;
use vpw_game::{Game, NoLibraries, Resources};

fn fixture(extension: &str) -> VPX {
    let mut table = VPX::default();
    table.gamedata.right = 1000.;
    table.gamedata.bottom = 2000.;
    table.gamedata.name = "UltraDMD Test".into();
    table.gamedata.code=r#"
        Dim ud, clip
        Sub Table1_Init()
            Set ud = CreateObject("UltraDMD.DMDObject")
            ud.Init
            ud.SetProjectFolder ".\Example.UltraDMD\"
            clip = ud.RegisterVideo(0, True, "sample.webm")
            ud.DisplayScene00ExWithId "movie", False, CStr(clip), "VIDEO", 15, -1, "TEST", 15, -1, 14, -1, 14
        End Sub
        Sub Table1_KeyDown(key)
            If key = LeftFlipperKey Then
                ud.CancelRenderingWithId "movie"
                ud.DisplayScoreboard00 2, 1, 1234567, 987, 0, 0, "BALL 1", "FREE PLAY"
            End If
        End Sub
    "#.replace("sample.webm",&format!("sample.{extension}")).as_bytes().into();
    table
}

#[test]
fn standalone_controller_draws_a_scoreboard_after_cancelling_a_video() {
    let table = fixture("webm");
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.flex_dmd().render(0).unwrap();
    assert_eq!(game.flex_dmd().stats()["scene"], "movie");
    game.key("KeyZ", true);
    game.flex_dmd().render(1).unwrap();
    assert_eq!(
        game.flex_dmd().stats()["labels"],
        serde_json::json!(["1,234,567", "987", "BALL 1", "FREE PLAY"])
    );
}

#[test]
#[ignore = "Build the VPX input for the opt-in browser video test"]
fn export_video_fixture() {
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scripted-tables");
    std::fs::create_dir_all(&output).unwrap();
    for extension in ["webm", "mp4"] {
        let folder = output.join(extension);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("Example.vpx"),
            vpin::vpx::to_bytes(&fixture(extension)).unwrap(),
        )
        .unwrap();
    }
}

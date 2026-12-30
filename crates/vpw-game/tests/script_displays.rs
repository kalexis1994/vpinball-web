use std::rc::Rc;
use vpin::vpx::{
    VPX,
    collection::Collection,
    gameitem::{GameItemEnum as Part, light::Light, lightsequencer::LightSequencer},
};
use vpw_game::{Game, NoLibraries, Resources};
use vpw_vbscript::{object::Object, value::Value};

fn sequencer(script: &str) -> Game {
    let mut table = VPX::default();
    table.gamedata.right = 100.;
    table.gamedata.bottom = 100.;
    table.gamedata.code = script.as_bytes().into();
    table.collections.push(Collection {
        name: "Bank".into(),
        items: vec!["Bulb".into()],
        fire_events: false,
        stop_single_events: false,
        group_elements: false,
    });
    let mut light = Light {
        name: "Bulb".into(),
        state: Some(0.),
        ..Default::default()
    };
    light.center.x = 20.;
    light.center.y = 80.;
    table.gameitems.push(Part::Light(light));
    table.gameitems.push(Part::LightSequencer(LightSequencer {
        name: "Chase".into(),
        collection: "BANK".into(),
        update_interval: 5,
        ..Default::default()
    }));
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.new_frame();
    game
}

fn advance(game: &mut Game, ms: u32) {
    for _ in 0..ms {
        game.step();
    }
    game.new_frame();
}

#[test]
fn a_trailing_edge_and_play_done_observe_the_authored_state() {
    let mut game = sequencer(
        r#"
        Dim finished
        Sub Table1_Init
            Chase.Play SeqUpOn, 1, 1, 0
            Chase.UpdateInterval = 99
        End Sub
        Sub Chase_PlayDone
            finished = finished + 1
            Chase.Play SeqAllOff
        End Sub
    "#,
    );
    let bulb = game.items().get("Bulb").unwrap();
    advance(&mut game, 5);
    assert_eq!(bulb.light_state(), 1);
    assert_eq!(bulb.get("State", &[]).unwrap().to_int().unwrap(), 0);
    bulb.set("State", &[], Value::Long(1), false).unwrap();
    advance(&mut game, 5);
    assert_eq!(bulb.light_state(), 0);
    advance(&mut game, 20);
    advance(&mut game, 5);
    assert_eq!(game.sequence_counts(), (6, 1));
    assert_eq!(
        game.script()
            .get_global("finished")
            .unwrap()
            .to_int()
            .unwrap(),
        1
    );
    let chase = game.items().get("Chase").unwrap();
    chase.get("StopPlay", &[]).unwrap();
    assert_eq!(bulb.light_state(), 1);
    advance(&mut game, 100);
    assert_eq!(game.sequence_counts(), (6, 1));
}

#[test]
fn blink_repeats_and_stop_cancels_the_rest_of_the_queue() {
    let mut game = sequencer(
        "Sub Table1_Init\nChase.Play SeqBlinking, 0, 2, 10\nChase.Play SeqAllOff\nChase.Play SeqUpOn, 1,1,0\nEnd Sub",
    );
    let bulb = game.items().get("Bulb").unwrap();
    for (ms, on) in [(5, 1), (10, 0), (10, 0), (10, 0), (5, 1)] {
        advance(&mut game, ms);
        assert_eq!(bulb.light_state(), on);
    }
    game.items()
        .get("Chase")
        .unwrap()
        .get("StopPlay", &[])
        .unwrap();
    advance(&mut game, 100);
    assert_eq!(bulb.light_state(), 0);
    assert_eq!(game.sequence_counts().1, 0);
}

#[test]
fn splash_returns_to_default_and_animation_expires_on_table_time() {
    let mut game = sequencer(
        r#"
        Sub Table1_Init
            Dim d
            Set d=CreateObject("PinUpPlayer.PinDisplay")
            d.LabelInit 1
            d.LabelNew 1,"Score","Test",10,255,0,1,0,0,10,1,0
            d.LabelShowPage 1,1,0,""
            d.LabelSet 1,"SCORE","420",0,"{'mt':1,'at':1,'fq':50,'len':200}"
            d.LabelSet 1,"Score","`u`",1,""
        End Sub
    "#,
    );
    let display = game.pin_display();
    let screen = display.screen(1).unwrap();
    let label = &screen.labels[0];
    assert_eq!(label.text, "420");
    assert_eq!(label.layout(1, 0, [100., 100.], [20., 10.]), None);
    let ([x, y], color) = label.layout(1, 51, [100., 100.], [20., 10.]).unwrap();
    assert_eq!(color, 255);
    assert!((x - 40.).abs() < 0.001 && (y - 10.).abs() < 0.001);
    assert_eq!(label.layout(1, 200, [100., 100.], [20., 10.]), None);
    drop(screen);
    display
        .get(
            "LabelShowPage",
            &[Value::Long(1), Value::Long(2), Value::Long(1)],
        )
        .unwrap();
    advance(&mut game, 999);
    assert_eq!(game.pin_display().screen(1).unwrap().page, 2);
    advance(&mut game, 1);
    assert_eq!(game.pin_display().screen(1).unwrap().page, 1);
}

#[test]
fn random_inverts_fractional_light_levels_and_rejects_queue_overflow() {
    let mut game =
        sequencer("Sub Table1_Init\nBulb.State=0.4\nChase.Play SeqRandom, 1,1,5\nEnd Sub");
    advance(&mut game, 5);
    let bulb = game.items().get("Bulb").unwrap();
    assert_eq!(bulb.light_state(), 0);
    advance(&mut game, 5);
    assert_eq!(bulb.lamp().unwrap().state(), 0.4);
    let chase = game.items().get("Chase").unwrap();
    for _ in 0..99 {
        chase.get("Play", &[Value::Long(1)]).unwrap();
    }
    assert!(chase.get("Play", &[Value::Long(1)]).is_err());
    chase.get("Play", &[Value::Long(1001)]).unwrap();
    assert_eq!(bulb.light_state(), 1);
}

#[test]
fn gif_labels_accept_loose_numeric_properties_and_zero_sized_placeholders() {
    let game = sequencer(
        r#"
        Sub Table1_Init
            Dim d
            Set d=CreateObject("PinUpPlayer.PinDisplay")
            d.LabelNew 1,"Overlay","Test",10,255,0,1,0,0,10,1,0
            d.LabelShowPage 1,1,0,""
            d.LabelSet 1,"overlay","Gif\Blank.gif",1,"{'mt':2,'width':0,'height':0., 'anigif':130,}"
        End Sub
    "#,
    );
    let screen = game.pin_display().screen(1).unwrap();
    let label = &screen.labels[0];
    assert_eq!(label.image.as_deref(), Some("gif/blank.gif"));
    assert_eq!(label.image_percent, [0., 0.]);
    assert_eq!(label.interval_ms, 40);
}

#[test]
fn only_the_current_music_track_can_fire_the_next_display_event() {
    let mut game = sequencer(
        r#"
        Sub Table1_Init
            PlayMusic "first.mp3"
            EndMusic
            PlayMusic "Folder\Second.mp3", 0.5
        End Sub
        Sub Table1_MusicDone
            PlayMusic "next.mp3"
        End Sub
    "#,
    );
    game.music_finished(1);
    let track = game.music_track();
    assert_eq!(track["path"], "folder/second.mp3");
    assert_eq!(track["volume"], 0.5);
    game.music_finished(track["generation"].as_u64().unwrap() as u32);
    assert_eq!(game.music_track()["path"], "next.mp3");
}

#[test]
fn pack_channels_route_startup_and_queued_events_independently() {
    let display = vpw_game::pin_display::PinDisplay::default();
    let mut media = display.media.borrow_mut();
    media.trigger("E605");
    media.configure_volume("", "2,Glass,BG,Main.mov,0,ForceBack,,\n12,Topper,,,0,off,,\n13,Video,,,0,ForcePopBack,,\"2,10,20,70,50\"\n14,Image,,,0,ForceBack,,\"2,0,0,100,100\"");
    media.configure("1,1,Overlay,D0,14,Art,Layer.png,,1,,,,SetBG,0\n2,1,Movie,E605,13,Video,Intro.mp4,,10,,,,Loop,0");
    assert_eq!(media.panels[&2].channel.descriptor()["path"], "bg/main.mov");
    assert!(!media.panels.contains_key(&12));
    assert_eq!(media.panels[&13].rect, [0.1, 0.2, 0.7, 0.5]);
    assert_eq!(
        media.panels[&13].channel.descriptor()["path"],
        "video/intro.mp4"
    );
    assert_eq!(
        media.panels[&14].channel.descriptor()["path"],
        "art/layer.png"
    );
    assert!(media.descriptor().is_null());
}

#[test]
fn pinup_applies_playlist_then_screen_gain_and_keeps_repeated_media_running() {
    let display = vpw_game::pin_display::PinDisplay::default();
    let mut media = display.media.borrow_mut();
    media.configure_volume("0,Scene,,0,1,150,0", "2,Other,,,,,80,\n1,FullDMD,,,,,50,");
    media.configure("1,1,BG,D1,1,Scene,Base.mp4,,1,,,,SetBG,0\n2,1,Event,D2,1,Scene,Bonus.mp4,70,10,,,,normal,0");
    media.trigger("D1");
    assert_eq!(media.descriptor()["volume"], 75);
    media.trigger("D2");
    assert_eq!(media.descriptor()["volume"], 35);
    let generation = media.generation;
    media.play("scene/bonus.mp4".into(), -1, 10);
    assert_eq!(media.generation, generation);
    assert_eq!(media.descriptor()["volume"], 75);
    media.set_current_volume(0);
    assert_eq!(media.descriptor()["volume"], 1);
    media.set_current_volume(500);
    assert_eq!(media.descriptor()["volume"], 100);
    media.finished(generation);
    assert_eq!(media.descriptor()["volume"], 75);
}

#[test]
fn startup_events_replay_after_pack_load_and_stale_decoders_cannot_stop_new_clips() {
    let display = vpw_game::pin_display::PinDisplay::default();
    let mut media = display.media.borrow_mut();
    media.trigger("D1");
    media.configure("1,1,BG,D1,1,Scene,Base.mp4,,1,,,,SetBG,0\n2,1,\"Score, bonus\",D2,1,Scene,Bonus.mp4,50,10,2,,,normal,0");
    assert_eq!(media.descriptor()["path"], "scene/base.mp4");
    let old = media.generation;
    media.trigger("D2");
    media.play("Scene/Low.mp4".into(), 100, 2);
    media.finished(old);
    assert_eq!(media.descriptor()["path"], "scene/bonus.mp4");
    assert_eq!(media.descriptor()["lengthMs"], 2000);
    let current = media.generation;
    media.finished(current);
    assert_eq!(media.descriptor()["path"], "scene/base.mp4");
}

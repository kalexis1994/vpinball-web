//! B2S.Server forwards primary controller calls to the same ROM instance
//! as VPinMAME.Controller. LoadVPMALT creates a display-only server.
//! Default data IDs follow Visual Pinball plugins/b2s/B2SServer.h.
use super::Controller;
use std::{cell::RefCell, rc::Rc};
use vpw_table::backglass::{BackglassLayout, Digit, Signals};
use vpw_vbscript::{
    error::{Error, Result},
    object::Object,
    value::Value,
};

#[derive(Default)]
pub(super) struct BackglassServer {
    controller: Option<Rc<Controller>>,
    pub layout: BackglassLayout,
    state: RefCell<Signals>,
}

impl BackglassServer {
    pub fn new(controller: Option<Rc<Controller>>, layout: BackglassLayout) -> Self {
        Self {
            controller,
            layout,
            state: Default::default(),
        }
    }

    pub(super) fn signals(&self) -> Signals {
        self.state.borrow().clone()
    }

    fn set_text(&self, display: u16, text: &str) {
        let Some(window) = self
            .layout
            .windows
            .iter()
            .find(|w| w.id == display && w.segments != 0)
        else {
            return;
        };
        let mut state = self.state.borrow_mut();
        let mut offset = 0;
        for ch in text.chars() {
            if offset >= window.digits {
                break;
            }
            if ch == '.' && offset > 0 {
                if let Some(Digit::Character(_, dot)) =
                    state.digits.get_mut(&(window.first + offset - 1))
                {
                    *dot = true;
                }
            } else {
                state
                    .digits
                    .insert(window.first + offset, Digit::Character(ch, false));
                offset += 1;
            }
        }
    }
}

impl Object for BackglassServer {
    fn type_name(&self) -> &'static str {
        "B2S.Server"
    }

    fn set(&self, name: &str, args: &[Value], value: Value, by_ref: bool) -> Result<()> {
        match name.to_ascii_lowercase().as_str() {
            "b2sname" | "tablename" => Ok(()),
            _ => self
                .controller
                .as_ref()
                .ok_or_else(|| Error::no_such_member(name))?
                .set(name, args, value, by_ref),
        }
    }

    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let command = name.to_ascii_lowercase();
        let invalid = || Error::new(5, "Expected a B2S output ID and value");
        if !command.starts_with("b2s") {
            if let Some(controller) = &self.controller {
                // LoadEM calls Run without assigning a ROM name.
                if command == "run" && controller.get("GameName", &[])?.to_str()?.is_empty() {
                    return Ok(Value::Empty);
                }
                return controller.get(name, args);
            }
            return match command.as_str() {
                "run" | "stop" => Ok(Value::Empty),
                _ => Err(Error::no_such_member(name)),
            };
        }
        if let [key, value] = args {
            let id = u16::try_from(key.to_int()?).map_err(|_| invalid())?;
            match command.as_str() {
                "b2ssetleddisplay" => {
                    self.set_text(id, &value.to_str()?);
                    return Ok(Value::Empty);
                }
                "b2ssetled" | "b2ssetscoredigit" | "b2ssetreel" => {
                    let digit = match (command.as_str(), value) {
                        ("b2ssetled", Value::Str(text)) => {
                            Digit::Character(text.chars().next().unwrap_or(' '), false)
                        }
                        ("b2ssetled", _) => Digit::Mask(value.to_int()? as u16),
                        _ => Digit::Number(value.to_int()?),
                    };
                    self.state.borrow_mut().digits.insert(id, digit);
                    return Ok(Value::Empty);
                }
                _ => {}
            }
        }
        if let [value] = args {
            let player_number = |prefix: &str, limit: u16| {
                command
                    .strip_prefix(prefix)?
                    .parse::<u16>()
                    .ok()
                    .filter(|p| (1..=limit).contains(p))
            };
            if let Some(player) = player_number("b2ssetscoreplayer", 6) {
                self.state
                    .borrow_mut()
                    .players
                    .insert(player, value.to_int()?.max(0) as u32);
                return Ok(Value::Empty);
            }
            if let Some(player) = player_number("b2ssetscorerolloverplayer", 4) {
                self.state
                    .borrow_mut()
                    .data
                    .insert(24 + player, value.to_int()?);
                return Ok(Value::Empty);
            }
        }
        let default_id = match command.as_str() {
            "b2ssetcredits" => 29,
            "b2ssetplayerup" => 30,
            "b2ssetcanplay" => 31,
            "b2ssetballinplay" => 32,
            "b2ssettilt" => 33,
            "b2ssetmatch" => 34,
            "b2ssetgameover" => 35,
            "b2ssetshootagain" => 36,
            "b2ssetdata" | "b2ssetscore" | "b2ssetscoreplayer" | "b2ssetscorerollover" => 0,
            _ => return Err(Error::no_such_member(name)),
        };
        let (id, value) = match args {
            [value] if default_id != 0 => (default_id, value.to_int()?),
            [id, value] => (
                u16::try_from(id.to_int()?).map_err(|_| invalid())?,
                value.to_int()?,
            ),
            _ => return Err(invalid()),
        };
        let mut signals = self.state.borrow_mut();
        match command.as_str() {
            "b2ssetscore" => {
                if let Some(w) = self.layout.windows.iter().find(|w| w.id == id) {
                    for offset in 0..w.digits {
                        signals.digits.remove(&(w.first + offset));
                    }
                }
                signals.displays.insert(id, value.max(0) as u32);
            }
            "b2ssetcredits" => {
                signals.digits.insert(id, Digit::Number(value));
                signals.data.insert(id, value);
            }
            "b2ssetscoreplayer" => {
                signals.players.insert(id, value.max(0) as u32);
            }
            _ => {
                signals.data.insert(id, value);
            }
        }
        Ok(Value::Empty)
    }
}

#[test]
fn primary_forwards_controller_calls_but_em_run_needs_no_rom() {
    let controller = Rc::new(Controller::new(
        Rc::new(super::Machine::new()),
        Rc::new(super::NoRoms),
    ));
    let server = BackglassServer::new(Some(controller.clone()), Default::default());
    server.get("Run", &[]).unwrap();
    server
        .set("GameName", &[], Value::str("pb_l5"), false)
        .unwrap();
    assert_eq!(
        controller
            .get("GameName", &[])
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "pb_l5"
    );
    assert!(server.get("Run", &[]).is_err());
    server
        .get("B2SSetScorePlayer4", &[Value::Long(357)])
        .unwrap();
    server
        .get("B2SSetScoreRolloverPlayer4", &[Value::Long(1)])
        .unwrap();
    assert_eq!(server.signals().players[&4], 357);
    assert_eq!(server.signals().value(28), 1);
}

#[test]
fn led_text_merges_decimal_points_and_preserves_untouched_digits() {
    let mut layout = BackglassLayout::default();
    layout.windows.push(vpw_table::backglass::ScoreWindow {
        id: 3,
        first: 8,
        digits: 4,
        segments: 14,
    });
    let server = BackglassServer::new(None, layout);
    let n = Value::Long;
    server.get("B2SSetLED", &[n(11), n(128)]).unwrap();
    server
        .get("B2SSetLEDDisplay", &[n(3), Value::str("A.1")])
        .unwrap();
    server.get("B2SSetLED", &[n(10), Value::str("9")]).unwrap();
    let state = server.signals();
    assert_eq!(state.digits[&8], Digit::Character('A', true));
    assert_eq!(state.digits[&9], Digit::Character('1', false));
    assert_eq!(state.digits[&10], Digit::Character('9', false));
    assert_eq!(state.digits[&11], Digit::Mask(128));
    server.get("B2SSetScore", &[n(3), n(23)]).unwrap();
    assert!(server.signals().digits.is_empty());
}

#[test]
fn separates_score_targets_and_supports_both_lamp_signatures() {
    let server = BackglassServer::default();
    let n = Value::Long;
    server.get("B2SSetScore", &[n(1), n(42)]).unwrap();
    server.get("B2SSetScorePlayer", &[n(1), n(93)]).unwrap();
    server.get("B2SSetBallInPlay", &[n(3)]).unwrap();
    server.get("B2SSetGameOver", &[n(45), n(1)]).unwrap();
    let s = server.signals();
    assert_eq!((s.displays[&1], s.players[&1]), (42, 93));
    assert_eq!((s.value(32), s.value(35), s.value(45)), (3, 0, 1));
}

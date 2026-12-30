//! Auxiliary B2S.Server output used by controller.vbs LoadVPMALT.
//! Default data IDs follow Visual Pinball plugins/b2s/B2SServer.h.
use std::cell::RefCell;
use vpw_table::backglass::Signals;
use vpw_vbscript::{
    error::{Error, Result},
    object::Object,
    value::Value,
};

#[derive(Default)]
pub(super) struct BackglassServer(RefCell<Signals>);

impl BackglassServer {
    pub(super) fn signals(&self) -> Signals {
        self.0.borrow().clone()
    }
}

impl Object for BackglassServer {
    fn type_name(&self) -> &'static str {
        "B2S.Server"
    }

    fn set(&self, name: &str, _: &[Value], _: Value, _: bool) -> Result<()> {
        match name.to_ascii_lowercase().as_str() {
            "b2sname" | "tablename" => Ok(()),
            _ => Err(Error::no_such_member(name)),
        }
    }

    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let command = name.to_ascii_lowercase();
        let default_id = match command.as_str() {
            "run" | "stop" => return Ok(Value::Empty),
            "b2ssetcredits" => 29,
            "b2ssetplayerup" => 30,
            "b2ssetcanplay" => 31,
            "b2ssetballinplay" => 32,
            "b2ssettilt" => 33,
            "b2ssetmatch" => 34,
            "b2ssetgameover" => 35,
            "b2ssetshootagain" => 36,
            "b2ssetdata" | "b2ssetscore" | "b2ssetscoreplayer" => 0,
            _ => return Err(Error::no_such_member(name)),
        };
        let invalid = || Error::new(5, "Expected a B2S output ID and value");
        let (id, value) = match args {
            [value] if default_id != 0 => (default_id, value.to_int()?),
            [id, value] => (
                u16::try_from(id.to_int()?).map_err(|_| invalid())?,
                value.to_int()?,
            ),
            _ => return Err(invalid()),
        };
        let mut signals = self.0.borrow_mut();
        match command.as_str() {
            "b2ssetscore" => {
                signals.displays.insert(id, value.max(0) as u32);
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

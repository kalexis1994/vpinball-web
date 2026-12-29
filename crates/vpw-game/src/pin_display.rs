//! Compatibility for script-driven tables when the external PinUp Player
//! display is absent. No COM automation, filesystem access or media playback.
use vpw_vbscript::{
    error::{Error, Result},
    object::Object,
    value::Value,
};

pub struct OfflineDisplay;

impl Object for OfflineDisplay {
    fn type_name(&self) -> &'static str {
        "PinDisplay"
    }

    fn get(&self, name: &str, _args: &[Value]) -> Result<Value> {
        match name.to_ascii_lowercase().as_str() {
            "getroot" => Ok(Value::str("")),
            "b2sinit" | "b2sdata" | "setscreenex" | "setbackground" | "labelinit" | "labelnew"
            | "labelset" | "labelshowpage" | "playlistplayex" | "playstop" | "sendmsg" => {
                Ok(Value::Empty)
            }
            _ => Err(Error::no_such_member(name)),
        }
    }
}

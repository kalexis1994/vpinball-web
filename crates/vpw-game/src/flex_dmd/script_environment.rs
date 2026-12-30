//! Table-local project directory and display preferences. No OS or registry access.
use super::{Error, FlexDmd, Object, Rc, Result, Value, arg};
use vpw_vbscript::scripting::FileSystem;

struct ProjectFiles(Rc<FlexDmd>);
struct DisplayPreferences(Rc<FlexDmd>);

impl FlexDmd {
    pub(crate) fn script_environment(self: &Rc<Self>, id: &str) -> Value {
        if id == "wscript.shell" {
            Value::Object(Rc::new(DisplayPreferences(self.clone())))
        } else {
            Value::Object(Rc::new(ProjectFiles(self.clone())))
        }
    }
}

impl Object for ProjectFiles {
    fn type_name(&self) -> &'static str {
        "FileSystemObject"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        match name.to_ascii_lowercase().as_str() {
            "getabsolutepathname" => Ok(Value::str(arg(args, 0)?.to_str()?)),
            "folderexists" => Ok(Value::Bool(
                self.0.media.borrow().has_folder(&arg(args, 0)?.to_str()?),
            )),
            _ => FileSystem.get(name, args),
        }
    }
    fn set(&self, name: &str, args: &[Value], value: Value, by_ref: bool) -> Result<()> {
        FileSystem.set(name, args, value, by_ref)
    }
}

impl Object for DisplayPreferences {
    fn type_name(&self) -> &'static str {
        "WScript.Shell"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let method = name.to_ascii_lowercase();
        if !matches!(method.as_str(), "regread" | "regwrite") {
            return Err(Error::no_such_member(name));
        }
        let path = arg(args, 0)?.to_str()?.to_ascii_lowercase();
        let key = path
            .strip_prefix("hkcu\\software\\ultradmd\\")
            .filter(|key| {
                matches!(
                    *key,
                    "color" | "fullcolor" | "hidevdmd" | "x" | "y" | "w" | "h"
                )
            })
            .ok_or_else(Error::invalid_call)?;
        if method == "regread" {
            return Ok(self
                .0
                .preferences
                .borrow()
                .get(key)
                .map_or(Value::Empty, Value::str));
        }
        let value = arg(args, 1)?.to_str()?;
        if key == "color" {
            let color = match value.to_ascii_lowercase().as_str() {
                "blue" => Some(0xff0000),
                "tomato" => Some(0x4763ff),
                "red" => Some(0x0000ff),
                "white" => Some(0xffffff),
                _ => None,
            };
            if let Some(color) = color {
                self.0.color.set(color);
            }
        }
        self.0
            .preferences
            .borrow_mut()
            .insert(key.to_string(), value);
        Ok(Value::Empty)
    }
}

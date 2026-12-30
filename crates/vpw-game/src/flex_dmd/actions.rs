use super::{Error, Object, Result, Value, arg, number, object};
use std::{cell::RefCell, rc::Rc};

pub struct Factory;
pub enum Action {
    Sequence(RefCell<Vec<Rc<Action>>>),
    Repeat(Rc<Action>, i32),
    Show(bool),
    Wait(f64),
    Move([i32; 2], f64),
}

impl Object for Factory {
    fn type_name(&self) -> &'static str {
        "Object"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let action = match name.to_ascii_lowercase().as_str() {
            "sequence" => Action::Sequence(RefCell::default()),
            "repeat" => Action::Repeat(object(args, 0)?, number(args, 1)?),
            "show" => Action::Show(arg(args, 0)?.to_bool()?),
            "wait" => Action::Wait(arg(args, 0)?.to_number()?.max(0.)),
            "moveto" => Action::Move(
                [number(args, 0)?, number(args, 1)?],
                arg(args, 2)?.to_number()?.max(0.),
            ),
            _ => return Err(Error::no_such_member(name)),
        };
        Ok(Value::Object(Rc::new(action)))
    }
}

impl Object for Action {
    fn type_name(&self) -> &'static str {
        "Object"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        if let Self::Sequence(steps) = self
            && name.eq_ignore_ascii_case("add")
        {
            let next = object::<Action>(args, 0)?;
            if next.contains(self, 0) {
                return Err(Error::invalid_call());
            }
            steps.borrow_mut().push(next);
            return Ok(Value::Empty);
        }
        Err(Error::no_such_member(name))
    }
}

impl Action {
    fn contains(&self, target: &Self, depth: usize) -> bool {
        if std::ptr::eq(self, target) || depth >= 32 {
            return true;
        }
        match self {
            Self::Sequence(steps) => steps.borrow().iter().any(|s| s.contains(target, depth + 1)),
            Self::Repeat(step, _) => step.contains(target, depth + 1),
            _ => false,
        }
    }
    fn duration(&self) -> f64 {
        match self {
            Self::Sequence(steps) => steps.borrow().iter().map(|s| s.duration()).sum(),
            Self::Repeat(step, n) => {
                if *n <= 0 {
                    f64::INFINITY
                } else {
                    step.duration() * f64::from(*n)
                }
            }
            Self::Wait(t) | Self::Move(_, t) => *t,
            Self::Show(_) => 0.,
        }
    }
    // Seek directly into a repeat, including when a browser frame skips
    // several complete blink periods.
    pub fn apply(
        &self,
        mut time: f64,
        origin: [i32; 2],
        bounds: &mut [i32; 4],
        visible: &mut bool,
    ) -> bool {
        match self {
            Self::Sequence(steps) => {
                for step in steps.borrow().iter() {
                    if !step.apply(time, origin, bounds, visible) {
                        return false;
                    }
                    time -= step.duration();
                }
            }
            Self::Repeat(step, _) => {
                let period = step.duration();
                if period > 0. && time < self.duration() {
                    step.apply(time % period, origin, bounds, visible);
                    return false;
                }
                step.apply(period, origin, bounds, visible);
            }
            Self::Move(to, duration) => {
                let fraction = if time >= *duration {
                    1.
                } else {
                    time / duration
                };
                for axis in 0..2 {
                    bounds[axis] = origin[axis]
                        + (f64::from(to[axis] - origin[axis]) * fraction).round() as i32;
                }
                return time >= *duration;
            }
            Self::Show(on) => *visible = *on,
            Self::Wait(duration) => return time >= *duration,
        }
        true
    }
}

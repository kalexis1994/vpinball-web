use super::{
    actions::{Action, Factory},
    font::Font,
    media::Clip,
    *,
};
use std::rc::Weak;

pub enum Kind {
    Group,
    Frame,
    Label(Rc<Font>, String),
    Picture(Rc<Clip>),
    Video(video::Playback),
}
impl Kind {
    fn preferred(&self) -> [i32; 2] {
        match self {
            Self::Label(font, text) => font.measure(text),
            Self::Video(playback) => playback.preferred(),
            Self::Picture(clip) => {
                let image = clip.frame(0);
                [image.width() as i32, image.height() as i32]
            }
            _ => [0, 0],
        }
    }
    fn matches(&self, key: &str) -> bool {
        matches!(
            (key, self),
            ("getactor", _)
                | ("getgroup", Self::Group)
                | ("getframe", Self::Frame)
                | ("getlabel", Self::Label(..))
                | ("getimage", Self::Picture(_))
                | ("getvideo", Self::Video(_))
        )
    }
}

struct Running {
    action: Rc<Action>,
    start: Option<u64>,
    origin: [i32; 2],
}
struct Properties {
    name: String,
    kind: Kind,
    bounds: [i32; 4],
    visible: bool,
    thickness: i32,
    color: i32,
    actions: Vec<Running>,
    epoch: Option<u64>,
}

pub struct Actor {
    props: RefCell<Properties>,
    this: Weak<Actor>,
    parent: RefCell<Weak<Actor>>,
    children: RefCell<Vec<Rc<Actor>>>,
}

impl Actor {
    pub fn new(name: String, kind: Kind) -> Rc<Self> {
        let [w, h] = kind.preferred();
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            parent: RefCell::default(),
            children: RefCell::default(),
            props: RefCell::new(Properties {
                name,
                kind,
                bounds: [0, 0, w, h],
                visible: true,
                thickness: 2,
                color: 0xffffff,
                actions: vec![],
                epoch: None,
            }),
        })
    }
    pub fn scene(&self) -> Option<String> {
        self.children
            .borrow()
            .first()
            .map(|a| a.props.borrow().name.clone())
    }
    pub fn visible_text(&self, labels: &mut Vec<String>) {
        let props = self.props.borrow();
        if !props.visible || labels.len() >= 64 {
            return;
        }
        if let Kind::Label(_, text) = &props.kind {
            labels.push(text.clone());
        }
        for child in self.children.borrow().iter() {
            child.visible_text(labels);
        }
    }
    pub fn set_size(&self, width: u32, height: u32) {
        self.props.borrow_mut().bounds[2..].copy_from_slice(&[width as i32, height as i32]);
    }
    fn find(&self, name: &str) -> Option<Rc<Actor>> {
        if self.props.borrow().name == name {
            return self.this.upgrade();
        }
        self.children
            .borrow()
            .iter()
            .find_map(|child| child.find(name))
    }
    fn detach(&self) {
        if let Some(parent) = self.parent.take().upgrade() {
            parent
                .children
                .borrow_mut()
                .retain(|a| !std::ptr::eq(&**a, self));
        }
    }
    fn attach(&self, child: Rc<Self>) -> Result<()> {
        if child.parent.borrow().ptr_eq(&self.this) {
            return Ok(());
        }
        let mut ancestor = self.this.upgrade();
        let mut depth = 0;
        while let Some(node) = ancestor {
            if Rc::ptr_eq(&node, &child) || depth >= 64 {
                return Err(Error::invalid_call());
            }
            ancestor = node.parent.borrow().upgrade();
            depth += 1;
        }
        child.detach();
        child.parent.replace(self.this.clone());
        child.props.borrow_mut().epoch = None;
        self.children.borrow_mut().push(child);
        Ok(())
    }

    pub fn draw(&self, image: &mut RgbaImage, now: u64, offset: [i32; 2], parent_visible: bool) {
        let mut props = self.props.borrow_mut();
        let Properties {
            bounds,
            visible,
            actions,
            epoch,
            ..
        } = &mut *props;
        let elapsed = now.saturating_sub(*epoch.get_or_insert(now));
        actions.retain_mut(|running| {
            let time = now.saturating_sub(*running.start.get_or_insert(now)) as f64 / 1000.;
            !running.action.apply(time, running.origin, bounds, visible)
        });
        let on = parent_visible && *visible;
        let [x, y, w, h] = *bounds;
        let (x, y) = (x + offset[0], y + offset[1]);
        let thickness = props.thickness;
        let color = props.color;
        match &mut props.kind {
            Kind::Video(video) => video.draw(image, now, [x, y, w, h], on),
            Kind::Group => {
                for child in self.children.borrow().iter() {
                    child.draw(image, now, [x, y], on)
                }
            }
            _ if !on => (),
            Kind::Label(font, text) => font.draw(image, text, [x, y, w, h]),
            Kind::Picture(clip) => {
                video::blit(image, clip.frame(elapsed), [x, y, w, h], 0);
            }
            Kind::Frame => {
                for row in y.max(0)..(y + h).min(image.height() as i32) {
                    for col in x.max(0)..(x + w).min(image.width() as i32) {
                        if (row - y)
                            .min(y + h - 1 - row)
                            .min(col - x)
                            .min(x + w - 1 - col)
                            < thickness
                        {
                            image.put_pixel(col as u32, row as u32, rgb(color));
                        }
                    }
                }
            }
        }
    }
}

impl Object for Actor {
    // The COM binding returns anonymous dispatch objects. Scripts check this
    // with TypeName before mounting a scene.
    fn type_name(&self) -> &'static str {
        "Object"
    }
    fn get(&self, name: &str, args: &[Value]) -> Result<Value> {
        let key = name.to_ascii_lowercase();
        match key.as_str() {
            "addactor" => {
                if !matches!(args.first(), Some(Value::Nothing)) {
                    self.attach(object(args, 0)?)?
                }
            }
            "removeall" => {
                for child in self.children.take() {
                    child.parent.take();
                }
            }
            "remove" => self.detach(),
            "getactor" | "getframe" | "getlabel" | "getgroup" | "getimage" | "getvideo"
            | "haschild" => {
                let child = self.find(&arg(args, 0)?.to_str()?);
                if key == "haschild" {
                    return Ok(Value::Bool(child.is_some()));
                }
                return Ok(child
                    .filter(|a| a.props.borrow().kind.matches(&key))
                    .map_or(Value::Nothing, |a| Value::Object(a)));
            }
            "actionfactory" => return Ok(Value::Object(Rc::new(Factory))),
            "seek" | "length" | "loop" | "paused" | "playspeed" => {
                if let Kind::Video(video) = &mut self.props.borrow_mut().kind {
                    return video.get(&key, args);
                }
                return Err(Error::no_such_member(name));
            }
            "addaction" => {
                let action = object(args, 0)?;
                let mut props = self.props.borrow_mut();
                let [x, y, _, _] = props.bounds;
                props.actions.push(Running {
                    action,
                    start: None,
                    origin: [x, y],
                });
            }
            "clearactions" => self.props.borrow_mut().actions.clear(),
            "setalignedposition" | "setbounds" | "setposition" | "setsize" => {
                let mut values = [0; 4];
                for (i, v) in values.iter_mut().enumerate().take(args.len()) {
                    *v = number(args, i)?
                }
                let mut props = self.props.borrow_mut();
                let [x, y, align, _] = values;
                let [_, _, w, h] = props.bounds;
                match key.as_str() {
                    "setbounds" => props.bounds = values,
                    "setposition" => props.bounds = [x, y, w, h],
                    "setsize" => props.bounds[2..].copy_from_slice(&[x, y]),
                    _ => {
                        let a = align.clamp(0, 8);
                        props.bounds = [x - w * (a % 3) / 2, y - h * (a / 3) / 2, w, h]
                    }
                }
            }
            "pack" => {
                let mut p = self.props.borrow_mut();
                let size = p.kind.preferred();
                p.bounds[2..].copy_from_slice(&size)
            }
            _ => {
                let p = self.props.borrow();
                return Ok(match key.as_str() {
                    "name" => Value::str(&p.name),
                    "visible" => Value::Bool(p.visible),
                    "x" => Value::Long(p.bounds[0]),
                    "y" => Value::Long(p.bounds[1]),
                    "width" => Value::Long(p.bounds[2]),
                    "height" => Value::Long(p.bounds[3]),
                    "thickness" => Value::Long(p.thickness),
                    "bordercolor" => Value::Long(p.color),
                    "text" | "font" => {
                        if let Kind::Label(font, text) = &p.kind {
                            if key == "font" {
                                Value::Object(font.clone())
                            } else {
                                Value::str(text)
                            }
                        } else {
                            return Err(Error::no_such_member(name));
                        }
                    }
                    _ => return Err(Error::no_such_member(name)),
                });
            }
        }
        Ok(Value::Empty)
    }
    fn set(&self, name: &str, _: &[Value], value: Value, _: bool) -> Result<()> {
        let key = name.to_ascii_lowercase();
        let mut p = self
            .props
            .try_borrow_mut()
            .map_err(|_| Error::invalid_call())?;
        match key.as_str() {
            "name" => p.name = value.to_str()?.to_string(),
            "visible" => p.visible = value.to_bool()?,
            "loop" | "paused" | "playspeed" => {
                if let Kind::Video(video) = &mut p.kind {
                    return video.set(&key, value);
                }
                return Err(Error::no_such_member(name));
            }
            "bordercolor" => p.color = value.to_number()? as i32,
            "thickness" => p.thickness = value.to_number()? as i32,
            "x" | "y" | "width" | "height" => {
                let axis = match key.as_str() {
                    "x" => 0,
                    "y" => 1,
                    "width" => 2,
                    _ => 3,
                };
                p.bounds[axis] = number(&[value], 0)?;
            }
            "text" | "font" => {
                let Kind::Label(font, text) = &mut p.kind else {
                    return Err(Error::no_such_member(name));
                };
                if key == "font" {
                    *font = object(&[value], 0)?
                } else {
                    *text = label_text(&value)?
                }
                let size = font.measure(text);
                p.bounds[2..].copy_from_slice(&size);
            }
            _ => return Err(Error::no_such_member(name)),
        }
        Ok(())
    }
}

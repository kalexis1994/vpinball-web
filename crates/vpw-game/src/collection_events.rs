//! Visual Pinball IEditable::TimerSetup and EventProxy::FireVoidGroupEvent.
//! Route events in table order, using the same zero-based indices the
//! script sees when indexing the collection.
use crate::items::Item;
use std::collections::HashMap;
use std::rc::Rc;
use vpin::vpx::VPX;
use vpw_vbscript::instance::{MAX_NAME, folded_name};
use vpw_vbscript::value::Value;

#[derive(Default)]
pub(crate) struct CollectionEvents {
    routes: HashMap<String, Routes>,
}

#[derive(Default)]
struct Routes {
    groups: Vec<(Rc<str>, i32)>,
    stop_single: bool,
}

impl CollectionEvents {
    pub fn new(table: &VPX, collections: &HashMap<Box<str>, Vec<Rc<Item>>>) -> Self {
        let mut events = Self::default();
        for group in &table.collections {
            if !group.fire_events && !group.stop_single_events {
                continue;
            }
            let name: Rc<str> = group.name.as_str().into();
            let members = &collections[group.name.to_ascii_lowercase().as_str()];
            for (index, member) in members.iter().enumerate() {
                let routes = events
                    .routes
                    .entry(member.name.to_ascii_lowercase())
                    .or_default();
                routes.stop_single |= group.stop_single_events;
                if group.fire_events {
                    routes.groups.push((name.clone(), index as i32));
                }
            }
        }
        events
    }

    /// Use the same routes for arming collision reports and for dispatch.
    /// The script can add procedures dynamically during table initialization.
    pub fn visit(&self, name: &str, mut handler: impl FnMut(&str, &[Value])) {
        if !self.routes.is_empty() {
            let mut buf = [0; MAX_NAME];
            if let Some(routes) = self.routes.get(folded_name(name, &mut buf).as_ref()) {
                for (group, index) in &routes.groups {
                    handler(group, &[Value::Long(*index)]);
                }
                if routes.stop_single {
                    return;
                }
            }
        }
        handler(name, &[]);
    }
}

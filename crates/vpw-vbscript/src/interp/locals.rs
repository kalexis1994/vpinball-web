//! Bind short parameter lists directly to the caller's evaluated argument
//! vector. The syntax tree already owns the names. Larger signatures and
//! dynamically declared locals still use the regular variable map.
use crate::ast::Proc;
use crate::instance::{Slot, Vars, read, slot};
use crate::value::{Array, Value};
use std::cell::RefCell;
use std::rc::Rc;

const MAX_POSITIONAL_PARAMS: usize = 6;

pub(super) struct Locals {
    parameters: Option<(Rc<Proc>, Vec<Slot>)>,
    variables: Vars,
}

impl Locals {
    pub(super) fn bind(procedure: &Rc<Proc>, mut args: Vec<Slot>) -> Self {
        let mut variables = Vars::new();
        for (index, parameter) in procedure.params.iter().enumerate() {
            if index == args.len() {
                args.push(slot(Value::Empty));
            } else if parameter.by_val {
                args[index] = slot(read(&args[index]).copy_variant());
            }
        }
        // A repeated name replaces its previous binding, including any
        // outstanding array element reference. Keep the map for that case.
        let params = &procedure.params;
        let parameters = if params.is_empty() {
            None
        } else if params.len() <= MAX_POSITIONAL_PARAMS
            && params.iter().enumerate().all(|(i, param)| {
                !params[..i]
                    .iter()
                    .any(|prior| prior.name.eq_ignore_ascii_case(&param.name))
            })
        {
            Some((procedure.clone(), args))
        } else {
            for (param, cell) in params.iter().zip(args) {
                variables.set_slot(&param.name, cell);
            }
            None
        };
        Self {
            parameters,
            variables,
        }
    }

    fn parameter(&self, name: &str) -> Option<&Slot> {
        let (procedure, args) = self.parameters.as_ref()?;
        let index = procedure
            .params
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name))?;
        args.get(index)
    }

    pub(super) fn get_folded(&self, key: &str) -> Option<&Slot> {
        self.parameter(key)
            .or_else(|| self.variables.get_folded(key))
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        self.parameter(name).is_some() || self.variables.contains(name)
    }

    pub(super) fn declare(&mut self, name: &str, value: Value) -> Slot {
        if let Some(cell) = self.parameter(name) {
            return cell.clone();
        }
        self.variables.declare(name, value)
    }

    pub(super) fn references_element(&self, array: &Rc<RefCell<Array>>) -> bool {
        self.parameters.as_ref().is_some_and(|(_, args)| {
            args.iter()
                .any(|cell| matches!(cell, Slot::Element(owner, _) if Rc::ptr_eq(owner, array)))
        }) || self.variables.references_element(array)
    }
}

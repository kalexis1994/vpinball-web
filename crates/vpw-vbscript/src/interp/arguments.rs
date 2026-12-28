//! Bind script parameters to storage before running the callee. Host calls
//! receive values and can only return arguments through explicit outputs.

use super::{Interpreter, find_member, ints};
use crate::ast::{Arg, Expr, Proc, PropKind};
use crate::error::{Error, Result};
use crate::instance::{Instance, Slot, read, slot};
use crate::value::{Array, Value};
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn readable_member(inst: &Instance, name: &str) -> Option<Rc<Proc>> {
    if name.is_empty() {
        return inst.def.members.iter().find(|p| p.is_default).cloned();
    }
    find_member(&inst.def, name, |p| {
        !matches!(p.property, Some(PropKind::Let | PropKind::Set))
    })
}

impl Interpreter {
    /// Windows VBScript raises error 10 instead of invalidating a live
    /// element reference. Passing the array itself does not lock its size.
    pub(super) fn check_array_resize(&self, array: &Rc<RefCell<Array>>) -> Result<()> {
        if self
            .frames
            .borrow()
            .iter()
            .any(|frame| frame.locals.references_element(array))
        {
            return Err(Error::new(10, "This array is fixed or temporarily locked"));
        }
        Ok(())
    }

    /// A subscript can itself call script. Capture its target once, in
    /// argument order, before the next argument can change the index.
    fn array_argument(&self, expr: &Expr) -> Result<Option<Slot>> {
        if let Expr::Index { base, args } = expr
            && let Expr::Ident(name) = &**base
            && let Some(cell) = self.lookup(name)
            && let Value::Array(array) = read(&cell)
        {
            let indices = ints(&self.eval_args(args)?)?;
            let offset = array.borrow().offset(&indices)?;
            return Ok(Some(Slot::Element(array, offset)));
        }
        Ok(None)
    }

    fn reference_argument(&self, expr: &Expr) -> Result<Slot> {
        if let Expr::Ident(name) = expr {
            // Reading an undeclared variable can create it. A procedure,
            // constant or host property instead yields a temporary value.
            if let Some(cell) = self.lookup(name) {
                return Ok(if self.is_const(name) {
                    slot(read(&cell).copy_variant())
                } else {
                    cell
                });
            }
            let value = self.eval_ident(name)?;
            return Ok(self.lookup(name).unwrap_or_else(|| slot(value)));
        }
        if let Some(element) = self.array_argument(expr)? {
            return Ok(element);
        }
        Ok(slot(self.eval(expr)?.copy_variant()))
    }

    pub(super) fn eval_arg_slots(&self, p: &Proc, args: &[Arg]) -> Result<Vec<Slot>> {
        args.iter()
            .enumerate()
            .map(|(i, arg)| match arg {
                None => Ok(slot(Value::Empty)),
                // invoke also handles calls from Rust, so it owns the ByVal copy.
                Some(e) if p.params.get(i).is_some_and(|param| param.by_val) => {
                    Ok(slot(self.eval(e)?))
                }
                Some(e) => self.reference_argument(e),
            })
            .collect()
    }

    pub(super) fn invoke_member_args(
        &self,
        obj: &Value,
        name: &str,
        args: &[Arg],
        statement: bool,
    ) -> Result<Value> {
        if let Value::Instance(inst) = obj
            && let Some(p) = readable_member(inst, name)
        {
            let slots = self.eval_arg_slots(&p, args)?;
            return self.invoke(&p, &slots, Some(inst.clone()));
        }
        if let Some(result) = self.invoke_output_member(obj, name, args) {
            return result;
        }
        let values = self.eval_args(args)?;
        if statement {
            self.call_member(obj, name, &values)
        } else {
            self.get_member(obj, name, &values)
        }
    }

    /// VPX DynamicTypeLibrary::Invoke treats converted plugin arguments as
    /// inputs. Only native APIs such as GetMaterial declare output slots.
    pub(super) fn invoke_output_member(
        &self,
        obj: &Value,
        name: &str,
        args: &[Arg],
    ) -> Option<Result<Value>> {
        let Value::Object(host) = obj else {
            return None;
        };
        let first = host.first_output(name)?;
        Some((|| {
            let mut values = Vec::with_capacity(args.len());
            let mut destinations = Vec::new();
            for (index, arg) in args.iter().enumerate() {
                match arg {
                    Some(expr) if index >= first => {
                        let target = self.reference_argument(expr)?;
                        values.push(read(&target));
                        destinations.push((index, target));
                    }
                    Some(expr) => values.push(self.eval(expr)?),
                    None => values.push(Value::Empty),
                }
            }
            let result = host.call_out(name, &mut values)?;
            for (index, target) in destinations {
                target.write(values[index].clone());
            }
            Ok(result)
        })())
    }
}

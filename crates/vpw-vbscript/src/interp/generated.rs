//! Timer callbacks often generate the same short scripts on every frame.
//! Reuse syntax only. Each call resolves names, arguments and scope again.
use crate::ast::{Expr, Program, StmtKind};
use crate::error::Result;
use crate::parser;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const MAX_SOURCE_BYTES: usize = 256;
const MAX_ENTRIES: usize = 128;

#[derive(Default)]
pub(super) struct GeneratedCode {
    expressions: RefCell<HashMap<Box<str>, Rc<Expr>>>,
    programs: RefCell<HashMap<Box<str>, Rc<Program>>>,
}

impl GeneratedCode {
    pub(super) fn expression(&self, src: &str) -> Result<Rc<Expr>> {
        cached(&self.expressions, src, parser::parse_expression, |_| true)
    }

    pub(super) fn statements(&self, src: &str) -> Result<Rc<Program>> {
        cached(&self.programs, src, parser::parse, |program| {
            // Preserve the identity of dynamically defined procedures.
            program.body.iter().all(|stmt| {
                matches!(
                    stmt.kind,
                    StmtKind::Call(_) | StmtKind::Assign { .. } | StmtKind::Nop
                )
            })
        })
    }
}

fn cached<T>(
    cache: &RefCell<HashMap<Box<str>, Rc<T>>>,
    src: &str,
    parse: impl FnOnce(&str) -> Result<T>,
    reusable: impl FnOnce(&T) -> bool,
) -> Result<Rc<T>> {
    if src.len() > MAX_SOURCE_BYTES {
        return parse(src).map(Rc::new);
    }
    if let Some(parsed) = cache.borrow().get(src) {
        return Ok(parsed.clone());
    }
    let parsed = Rc::new(parse(src)?);
    if reusable(&parsed) {
        let mut entries = cache.borrow_mut();
        if entries.len() == MAX_ENTRIES {
            entries.clear();
        }
        entries.insert(src.into(), parsed.clone());
    }
    Ok(parsed)
}

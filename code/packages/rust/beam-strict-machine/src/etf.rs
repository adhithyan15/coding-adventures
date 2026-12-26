//! The external term format, for the literals in `LitT`.
//!
//! Only the terms the back end writes: floats, character lists (`STRING_EXT`),
//! proper lists, `[]` and atoms. Anything else is `Unmodelled`.

use crate::chunks::Reader;
use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::limits::Budget;

/// One literal term, not yet placed on a heap.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Literal {
    Float(f64),
    Atom(String),
    Nil,
    /// A list of bytes (`STRING_EXT`).
    String(Vec<u8>),
    /// A proper list of other literals (`LIST_EXT` with a `[]` tail).
    List(Vec<Literal>),
}

/// How deep lists may nest; ours nest once. This is the bound on the recursion
/// in [`term`] (and on every later walk of a [`Literal`], including dropping
/// it).
const MAX_DEPTH: u32 = 16;

/// A whole literal table, once inflated: a count, then each term with its size.
pub(crate) fn table(data: &[u8], base: usize, budget: &mut Budget) -> Result<Vec<Literal>, LoadError> {
    let mut r = Reader::new(data, base);
    let n = r.count(5)?;
    let mut all = Vec::new();
    for _ in 0..n {
        let size = r.u32()? as usize;
        let at = r.offset();
        let mut t = Reader::new(r.take(size)?, at);
        if t.u8()? != 131 {
            return reject(LoadCode::Format, at, "a literal has no version byte");
        }
        let literal = term(&mut t, 0, budget)?;
        budget.push(&mut all, literal, at)?;
        t.finish()?;
    }
    r.finish()?;
    Ok(all)
}

fn term(r: &mut Reader<'_>, depth: u32, budget: &mut Budget) -> Result<Literal, LoadError> {
    let at = r.offset();
    if depth > MAX_DEPTH {
        return unmodelled("a deeply nested literal", at);
    }
    Ok(match r.u8()? {
        70 => {
            let b = r.take(8)?;
            let v = f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            if !v.is_finite() {
                return reject(LoadCode::Format, at, "an Erlang float is always finite");
            }
            Literal::Float(v)
        }
        106 => Literal::Nil,
        107 => {
            let b = r.take(2)?;
            let len = usize::from(u16::from_be_bytes([b[0], b[1]]));
            let bytes = r.take(len)?;
            budget.charge_memory(len, at)?;
            Literal::String(bytes.to_vec())
        }
        108 => {
            let n = r.count(1)?;
            // Never `with_capacity(n)`: `n` is only a claim, and at every
            // level of nesting it may claim all the bytes that are left.
            let mut items = Vec::new();
            for _ in 0..n {
                let item = term(r, depth + 1, budget)?;
                budget.push(&mut items, item, at)?;
            }
            if r.u8()? != 106 {
                return unmodelled("an improper literal list", at);
            }
            Literal::List(items)
        }
        119 => {
            let len = usize::from(r.u8()?);
            match std::str::from_utf8(r.take(len)?) {
                Ok(s) => {
                    budget.charge_memory(len, at)?;
                    Literal::Atom(s.to_string())
                }
                Err(_) => return reject(LoadCode::Format, at, "an atom is not UTF-8"),
            }
        }
        other => return unmodelled(format!("literal term tag {other}"), at),
    })
}

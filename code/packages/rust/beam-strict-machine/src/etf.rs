//! The external term format, for the literals in `LitT`.
//!
//! Only the terms the back end writes: floats, character lists (`STRING_EXT`),
//! proper lists, `[]` and atoms. Anything else is `Unmodelled`.

use crate::chunks::Reader;
use crate::error::{reject, unmodelled, LoadCode, LoadError};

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

/// How deep lists may nest; ours nest once.
const MAX_DEPTH: u32 = 16;

/// A whole literal table, once inflated: a count, then each term with its size.
pub(crate) fn table(data: &[u8], base: usize) -> Result<Vec<Literal>, LoadError> {
    let mut r = Reader::new(data, base);
    let n = r.count(5)?;
    let mut all = Vec::with_capacity(n);
    for _ in 0..n {
        let size = r.u32()? as usize;
        let at = r.offset();
        let mut t = Reader::new(r.take(size)?, at);
        if t.u8()? != 131 {
            return reject(LoadCode::Format, at, "a literal has no version byte");
        }
        all.push(term(&mut t, 0)?);
        t.finish()?;
    }
    r.finish()?;
    Ok(all)
}

fn term(r: &mut Reader<'_>, depth: u32) -> Result<Literal, LoadError> {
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
            Literal::String(r.take(len)?.to_vec())
        }
        108 => {
            let n = r.count(1)?;
            let mut items = Vec::with_capacity(n);
            for _ in 0..n {
                items.push(term(r, depth + 1)?);
            }
            if r.u8()? != 106 {
                return unmodelled("an improper literal list", at);
            }
            Literal::List(items)
        }
        119 => {
            let len = usize::from(r.u8()?);
            match std::str::from_utf8(r.take(len)?) {
                Ok(s) => Literal::Atom(s.to_string()),
                Err(_) => return reject(LoadCode::Format, at, "an atom is not UTF-8"),
            }
        }
        other => return unmodelled(format!("literal term tag {other}"), at),
    })
}

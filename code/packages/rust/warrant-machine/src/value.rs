//! # Flat bits and evaluator values
//!
//! A state is a flat vector of bits (leaf by leaf, least significant first; VER04y 3.6) on the
//! circuit side and an [`EvalValue`] on the evaluator side. These two functions go between
//! them, walking the type in declaration order:
//!
//! ```text
//!   record R(a: Bits<4>, c: Bool)     bits  a0 a1 a2 a3 c0
//!                                     value R{ a = Bits<4>(a3 a2 a1 a0), c = c0 }
//! ```

use coding_adventures_warrant_grammar::checker::Type;
use coding_adventures_warrant_grammar::codegen::EvalValue;
use std::collections::BTreeMap;

/// The records a machine's state and input types mention.
pub type Records = BTreeMap<String, Vec<(String, Type)>>;

/// The value of type `ty` whose flat bits start `bits`; consumes them.
///
/// `ty` is a checked hardware value (VER04y 3.2) of exactly the bits left, so a type outside
/// that fragment or a short vector is a bug, reported as `None`.
pub fn encode(records: &Records, ty: &Type, bits: &mut &[bool]) -> Option<EvalValue> {
    let mut take = |n: usize| {
        let (head, tail) = (bits.get(..n)?, bits.get(n..)?);
        *bits = tail;
        Some(head)
    };
    match ty {
        Type::Bool => Some(EvalValue::Bool(take(1)?[0])),
        Type::Bits(w) => {
            let v = take(*w as usize)?;
            let value = v
                .iter()
                .rev()
                .fold(0u32, |acc, &b| (acc << 1) | u32::from(b));
            Some(EvalValue::Bits { width: *w, value })
        }
        Type::Tuple(items) => items
            .iter()
            .map(|t| encode(records, t, bits))
            .collect::<Option<Vec<_>>>()
            .map(EvalValue::Tuple),
        Type::Adt(name) => {
            let fields = records.get(name)?;
            let fields = fields
                .iter()
                .map(|(_, t)| encode(records, t, bits))
                .collect::<Option<Vec<_>>>()?;
            Some(EvalValue::Con {
                ty: name.clone(),
                index: 0,
                ctor: name.clone(),
                record: true,
                fields,
            })
        }
        _ => None,
    }
}

/// Append the flat bits of `v` to `out`. `None` for a value outside the hardware fragment.
pub fn flatten(v: &EvalValue, out: &mut Vec<bool>) -> Option<()> {
    match v {
        EvalValue::Bool(b) => out.push(*b),
        EvalValue::Bits { width, value } => out.extend((0..*width).map(|i| (value >> i) & 1 == 1)),
        EvalValue::Tuple(items) | EvalValue::Con { fields: items, .. } => {
            for item in items {
                flatten(item, out)?;
            }
        }
        _ => return None,
    }
    Some(())
}

/// [`flatten`] into a new vector.
pub fn flat(v: &EvalValue) -> Option<Vec<bool>> {
    let mut out = Vec::new();
    flatten(v, &mut out)?;
    Some(out)
}

//! Caps, and the one walk that judges a value against them.
//!
//! A JSON value can be hostile in four independent ways, and each needs its
//! own number:
//!
//! ```text
//!   [0,0,0, ... a million ...]      many values     max_values
//!   [[[[[[[[ ... ]]]]]]]]           deep nesting    max_depth
//!   "aaaaaaaa ... megabytes"        much text       max_text_bytes
//!   "   ...  whitespace   ..."      long document   max_bytes
//! ```
//!
//! The byte cap is judged *before* parsing, so it also bounds what the parser
//! can build. The depth cap is given to the parser, so recursion stops while
//! reading. The others are judged by [`check_value`], which also judges values
//! built in memory: a core cannot emit what a host could not accept.

use crate::SeamError;
use coding_adventures_bounded_json::{JsonNumber, JsonValue};
use std::collections::BTreeSet;

/// The deepest any caller may set [`Limits::max_depth`]. The walks here are
/// recursive, so an unlimited depth would be a stack overflow (CWE-674).
pub const DEPTH_CEILING: usize = 64;

/// The caps on one wire document. Depth counts containers: a scalar document
/// has depth 0, `[]` needs `max_depth` 1, `[[]]` needs 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most bytes on the wire.
    pub max_bytes: usize,
    /// Most nested arrays and objects; never more than [`DEPTH_CEILING`].
    pub max_depth: usize,
    /// Most values, containers included. Member names are not values.
    pub max_values: usize,
    /// Most bytes in all strings and member names together.
    pub max_text_bytes: usize,
}

impl Limits {
    /// The default for what a host sends: an event is small.
    pub const EVENT: Self = Self {
        max_bytes: 16 * 1024,
        max_depth: 8,
        max_values: 256,
        max_text_bytes: 8 * 1024,
    };

    /// The default for what a core sends back: a screen may hold a list, such
    /// as the bars of a barcode.
    pub const SLOTS: Self = Self {
        max_bytes: 256 * 1024,
        max_depth: 16,
        max_values: 16 * 1024,
        max_text_bytes: 128 * 1024,
    };

    pub(crate) fn depth(&self) -> usize {
        self.max_depth.min(DEPTH_CEILING)
    }
}

/// The two sets of caps a step needs: one for what comes in, one for what
/// goes out. The application boundary picks them; nothing here is global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    /// Caps on events.
    pub event: Limits,
    /// Caps on slots.
    pub slots: Limits,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            event: Limits::EVENT,
            slots: Limits::SLOTS,
        }
    }
}

/// What is left of the value and text budgets while walking.
struct Budget {
    values: usize,
    text: usize,
    depth: usize,
}

impl Budget {
    fn text(&mut self, bytes: usize) -> Result<(), SeamError> {
        self.text = self.text.checked_sub(bytes).ok_or(SeamError::TooMuchText)?;
        Ok(())
    }
}

/// Judge a value against the depth, value and text caps, refuse duplicate
/// member names, and refuse numbers that would not survive a round trip.
///
/// `max_bytes` is not judged here: it is a property of the wire form.
pub fn check_value(value: &JsonValue, limits: &Limits) -> Result<(), SeamError> {
    let mut budget = Budget {
        values: limits.max_values,
        text: limits.max_text_bytes,
        depth: limits.depth(),
    };
    walk(value, 0, &mut budget)
}

/// [`check_value`] for an object whose members the caller holds by reference:
/// the envelope of an event, or a slot map. The object is charged here and its
/// values are walked at depth 1, so nothing has to be copied into a
/// [`JsonValue`] first. A copy would recurse through the whole value before
/// its depth had been judged (CWE-674).
///
/// The caller guarantees that the member names are distinct.
pub(crate) fn check_object<'a>(
    members: impl IntoIterator<Item = (&'a str, &'a JsonValue)>,
    limits: &Limits,
) -> Result<(), SeamError> {
    let mut budget = Budget {
        values: limits.max_values,
        text: limits.max_text_bytes,
        depth: limits.depth(),
    };
    budget.values = budget
        .values
        .checked_sub(1)
        .ok_or(SeamError::TooManyValues)?;
    if budget.depth == 0 {
        return Err(SeamError::TooDeep);
    }
    members.into_iter().try_for_each(|(name, member)| {
        budget.text(name.len())?;
        walk(member, 1, &mut budget)
    })
}

fn walk(value: &JsonValue, depth: usize, budget: &mut Budget) -> Result<(), SeamError> {
    budget.values = budget
        .values
        .checked_sub(1)
        .ok_or(SeamError::TooManyValues)?;
    match value {
        JsonValue::Null | JsonValue::Bool(_) => Ok(()),
        JsonValue::String(text) => budget.text(text.len()),
        // JSON has no NaN or infinity, and `UInteger` is reserved for values
        // past `i64::MAX`: a small one would be read back as `Integer`, so
        // decode(encode(x)) would not equal x.
        JsonValue::Number(number) => match number {
            JsonNumber::Float(float) if !float.is_finite() => Err(SeamError::BadNumber),
            JsonNumber::UInteger(unsigned) if i64::try_from(*unsigned).is_ok() => {
                Err(SeamError::BadNumber)
            }
            _ => Ok(()),
        },
        JsonValue::Array(items) => {
            if depth >= budget.depth {
                return Err(SeamError::TooDeep);
            }
            items
                .iter()
                .try_for_each(|item| walk(item, depth + 1, budget))
        }
        JsonValue::Object(members) => {
            if depth >= budget.depth {
                return Err(SeamError::TooDeep);
            }
            // A sorted set, not a scan of earlier members: a scan would be
            // quadratic in a hostile object (CWE-407).
            let mut names = BTreeSet::new();
            members.iter().try_for_each(|(name, member)| {
                budget.text(name.len())?;
                if !names.insert(name.as_str()) {
                    return Err(SeamError::DuplicateKey);
                }
                walk(member, depth + 1, budget)
            })
        }
    }
}

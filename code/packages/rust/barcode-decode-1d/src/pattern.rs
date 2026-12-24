//! # Matching measured widths against module patterns
//!
//! Code 128, EAN and UPC build every character from bars and spaces that are
//! whole numbers of a basic width, the **module**. Measured widths are never
//! whole, so we ask which table entry is closest.
//!
//! **Print growth.** Ink spreads, and thermal heads overheat: every bar comes
//! out a little fatter and every space next to it a little thinner. If `d` is
//! that growth:
//!
//! ```text
//!   measured bar   = true bar   + d
//!   measured space = true space - d
//! ```
//!
//! `d` is estimated from a pattern we already know (the start or guard bars)
//! and removed before matching.

/// Remove growth `delta` from widths whose first element is a bar
/// (`first_is_bar`) or a space. Returns `None` if an element would vanish.
pub(crate) fn corrected<const N: usize>(
    widths: [u32; N],
    delta: i64,
    first_is_bar: bool,
) -> Option<[u32; N]> {
    let mut out = [0u32; N];
    for (index, (slot, width)) in out.iter_mut().zip(widths).enumerate() {
        let is_bar = (index % 2 == 0) == first_is_bar;
        let value = i64::from(width) + if is_bar { -delta } else { delta };
        *slot = u32::try_from(value).ok().filter(|v| *v > 0)?;
    }
    Some(out)
}

/// Distance between measured widths and a pattern of `modules` modules.
///
/// Returns the summed error in thousandths of a module, or `None` if any one
/// element is off by more than `limit` thousandths.
pub(crate) fn distance<const N: usize>(
    widths: &[u32; N],
    pattern: &[u8; N],
    modules: u32,
    limit: u64,
) -> Option<u64> {
    let total: u64 = widths.iter().map(|w| u64::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut sum = 0u64;
    for (width, expected) in widths.iter().zip(pattern) {
        // Compare width/total*modules with `expected` without dividing early.
        let error = (u64::from(*width) * u64::from(modules)).abs_diff(u64::from(*expected) * total)
            * 1000
            / total;
        if error > limit {
            return None;
        }
        sum += error;
    }
    Some(sum)
}

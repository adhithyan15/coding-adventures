//! # The cost model (SAFEX20 §9, SAFEX21 §5.2) — **modelled**, not proved
//!
//! Let `P` be the weighted program size and `N` the input length in scalars.
//! The VM keeps at most one thread per instruction (at an `EqualText`, one per
//! scalar already compared, which its weight `K` pays for) at each of the `N + 1`
//! positions, and charges an instruction's weight when a thread executes it.
//! So one match operation is modelled to take at most
//!
//! ```text
//! P × K × (N + 1)      K = 1 here: each factor is inside P
//! ```
//!
//! metered steps. Example: `a+b` searched anywhere is `Char a; Split; Jmp;
//! Char b; Match`, so `P = 5`, and on 1 000 characters the bound is 5 005.
//!
//! What this bound does **not** cover:
//!
//! - **Iteration.** Under leftmost-longest, `find_all` may read past a match
//!   while looking for a longer one. It remembers the states that led nowhere
//!   ([`crate::memo`]), so while those marks fit in the workspace budget a
//!   whole `find_all`, `split` or `replace` is modelled at `3 × P × (N + 1)`
//!   steps. When they do not fit, the text may be read again by each of up to
//!   `N + 1` searches: `P × (N + 1)²`, which
//!   [`modelled_iteration_step_bound`] gives, and `max_iteration_steps` turns
//!   into a typed error.
//! - **Reading ahead for `text up to`** is outside the per-search formula.
//!   One automaton per stop set reads each scalar at most once in a call (a
//!   line, under `each line`), so the whole call adds at most
//!   `tables × (N + 1) × (2 + log letters)` metered steps, however many
//!   searches it runs.
//! - **Bookkeeping** that is bounded by a constant per metered step, such as
//!   noticing that an instruction already has a thread.
//!
//! The **enforced** guarantee is the meter in [`crate::Limits`], not this
//! formula. Tests and a debug assertion compare the two.

/// Modelled step bound for one search over `scalars` input scalars, or `None`
/// if it does not fit in a `u64`.
pub fn modelled_step_bound(weighted_size: u64, scalars: u64) -> Option<u64> {
    scalars.checked_add(1)?.checked_mul(weighted_size)
}

/// Modelled step bound for a whole `find_all`, `split` or `replace`.
pub fn modelled_iteration_step_bound(weighted_size: u64, scalars: u64) -> Option<u64> {
    modelled_step_bound(weighted_size, scalars)?.checked_mul(scalars.checked_add(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_are_checked_arithmetic() {
        assert_eq!(modelled_step_bound(5, 1000), Some(5005));
        assert_eq!(modelled_iteration_step_bound(2, 3), Some(32));
        assert_eq!(modelled_step_bound(2, u64::MAX), None);
        assert_eq!(modelled_step_bound(u64::MAX, 1), None);
        assert_eq!(modelled_iteration_step_bound(1, u64::MAX - 1), None);
    }
}

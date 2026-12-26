//! # A bounded proof about the Pike VM's meters (`cargo kani`)
//!
//! The thread list and the search itself have no harness: with their vectors,
//! reference counts and map, Kani did not finish on programs of two or three
//! instructions.

use super::*;

/// **Bound: 2 charges and 1 decode, any `u64` limits and amounts, from any
/// counts within them.** A count never goes down or wraps, never passes its
/// limit, a refused charge changes nothing, and once a budget is spent every
/// further charge is refused (a charge of no steps excepted).
#[kani::proof]
fn the_meters_only_go_up_and_stop_at_their_limits() {
    let limits = Limits {
        max_match_steps: kani::any(),
        max_decode_steps: kani::any(),
        ..Limits::default()
    };
    let mut meters = Meters::new(&limits, false);
    // Any counts a run of accepted charges can reach. Starting from zero, one
    // decode could never meet a spent budget.
    meters.usage.steps = kani::any();
    meters.usage.decode_steps = kani::any();
    kani::assume(meters.usage.steps <= limits.max_match_steps);
    kani::assume(meters.usage.decode_steps <= limits.max_decode_steps);
    for _ in 0..2 {
        let before = meters.usage.steps;
        let amount: u64 = kani::any();
        let spent = before == limits.max_match_steps;
        match meters.charge(amount) {
            Ok(()) => {
                assert!(before.checked_add(amount) == Some(meters.usage.steps));
                assert!(meters.usage.steps <= limits.max_match_steps);
                assert!(!spent || amount == 0);
            }
            Err(_) => assert_eq!(meters.usage.steps, before),
        }
    }
    let before = meters.usage.decode_steps;
    let spent = before == limits.max_decode_steps;
    match meters.decode() {
        Ok(()) => {
            assert!(!spent);
            assert_eq!(meters.usage.decode_steps, before + 1);
            assert!(meters.usage.decode_steps <= limits.max_decode_steps);
        }
        Err(_) => assert_eq!(meters.usage.decode_steps, before),
    }
}

/// **Bound: 1 pass of any number of positions at any price, any `u64` limits,
/// from any counts within them.** It charges both meters exactly or neither,
/// refuses only what does not fit, and never passes a limit.
#[kani::proof]
fn a_pass_charges_both_meters_or_neither() {
    let limits = Limits {
        max_match_steps: kani::any(),
        max_decode_steps: kani::any(),
        ..Limits::default()
    };
    let mut meters = Meters::new(&limits, false);
    meters.usage.steps = kani::any();
    meters.usage.decode_steps = kani::any();
    kani::assume(meters.usage.steps <= limits.max_match_steps);
    kani::assume(meters.usage.decode_steps <= limits.max_decode_steps);
    let (steps, decodes) = (meters.usage.steps, meters.usage.decode_steps);
    let (positions, price): (u64, u64) = (kani::any(), kani::any());
    let fits = positions
        .checked_mul(price)
        .and_then(|cost| steps.checked_add(cost))
        .is_some_and(|next| next <= limits.max_match_steps)
        && positions <= limits.max_decode_steps - decodes;
    assert_eq!(meters.pass(positions, price), fits);
    if fits {
        assert!(meters.usage.steps == steps + positions * price);
        assert!(meters.usage.decode_steps == decodes + positions);
        assert!(meters.usage.steps <= limits.max_match_steps);
        assert!(meters.usage.decode_steps <= limits.max_decode_steps);
    } else {
        assert!(meters.usage.steps == steps && meters.usage.decode_steps == decodes);
    }
}

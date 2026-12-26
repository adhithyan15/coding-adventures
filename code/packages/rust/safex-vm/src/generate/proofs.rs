//! # Bounded proofs about generation (`cargo kani`)

use super::derive::{line_breaks, line_limit};
use super::*;

/// **Bound: 2 charges, any `u64` limit and amounts.** The work count never
/// wraps; a charge succeeds only within the limit; once the budget is spent,
/// every further charge is refused, and after one refusal so is a charge of
/// nothing. The count starts anywhere within the limit.
#[kani::proof]
fn generation_work_stops_at_its_limit() {
    let limits = GenerationLimits {
        max_work: kani::any(),
        ..GenerationLimits::default()
    };
    let mut meter = Meter::new(limits);
    // Any count a run of accepted charges can reach.
    meter.work = kani::any();
    kani::assume(meter.work <= meter.limits.max_work);
    let mut refused = false;
    for _ in 0..2 {
        let before = meter.work;
        let amount: u64 = kani::any();
        let spent = before >= meter.limits.max_work;
        if meter.work(amount).is_ok() {
            assert!(before.checked_add(amount) == Some(meter.work));
            assert!(meter.work <= meter.limits.max_work);
            assert!(!spent || amount == 0);
            assert!(!refused);
        } else {
            refused = true;
            assert!(meter.work >= before);
        }
    }
}

/// **Bound: every text of 4 bytes from `{a, LF, CR}`, every start.** The line
/// limit taken from the list of breaks is where a direct `find` ends the line.
#[kani::proof]
#[kani::unwind(8)]
fn the_line_limit_is_where_find_ends_the_line() {
    let mut bytes = [0_u8; 4];
    for byte in &mut bytes {
        *byte = match kani::any::<u8>() % 3 {
            0 => b'a',
            1 => b'\n',
            _ => b'\r',
        };
    }
    let text = std::str::from_utf8(&bytes).unwrap();
    let from: usize = kani::any();
    kani::assume(from <= text.len());
    let meter = &mut Meter::new(GenerationLimits::default());
    let breaks = line_breaks(text, meter).unwrap();
    let expected = bytes[from..]
        .iter()
        .position(|&b| b == b'\n' || b == b'\r')
        .map_or(text.len(), |at| from + at);
    assert_eq!(line_limit(&breaks, from, text.len()), expected);
}

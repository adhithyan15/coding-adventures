//! # Property budgets (VER05 §5.3, #22650 §6)
//!
//! Both entry points honour `max_retries` and `max_shrink_steps`, so no
//! caller's setting is silently ignored. Only `check_property_with` can
//! produce `property-timeout`, because only its property receives a budget.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use coding_adventures_test_bootstrap::pbt::{
    check_property, check_property_with, gen_bounded_int, shrink_int, PbtOptions,
    FID_COUNTEREXAMPLE, FID_EXHAUSTED, FID_PANIC, FID_TIMEOUT,
};
use coding_adventures_test_bootstrap::{Deadline, ExecBudget, Limits, Verdict};

const ESCAPE: u32 = 100_000;

fn options(max_retries: usize, max_shrink_steps: usize) -> PbtOptions {
    PbtOptions {
        num_tests: 50,
        max_retries,
        max_shrink_steps,
        is_ci: false,
    }
}

fn failure(verdict: Verdict) -> (String, String) {
    match verdict {
        Verdict::Fail {
            failure_id,
            message,
        } => (failure_id.to_string(), message),
        Verdict::Pass => panic!("expected a failure"),
    }
}

/// Loops one tick per unit of `value` above `limit`, far past any budget.
fn slow_above(value: i128, limit: i128, budget: &ExecBudget<'_>) -> bool {
    if value > limit {
        for _ in 0..ESCAPE {
            budget.tick();
        }
    }
    true
}

fn shrink(value: i128, holds: &dyn Fn(&i128) -> bool) -> (i128, usize) {
    shrink_int(value, 0, 0, 1000, |v| holds(&v), 1000)
}

#[test]
fn a_hanging_property_is_a_minimized_property_timeout() {
    let (id, message) = failure(check_property_with(
        1,
        &options(0, 1000),
        Limits::default().max_steps(10),
        |rng| Ok(gen_bounded_int(rng, 0, 1000)),
        |&v, budget| slow_above(v, 300, budget),
        shrink,
    ));
    assert_eq!(id, FID_TIMEOUT);
    assert!(message.contains("minimal=301"), "{message}");
}

/// The engine tested with its own property engine: whatever the threshold, the
/// timeout is found and shrunk to exactly the first hanging input.
#[test]
fn property_every_hanging_property_times_out_at_its_threshold() {
    let outer = PbtOptions {
        num_tests: 40,
        ..options(0, 1000)
    };
    let verdict = check_property(
        14,
        &outer,
        |rng| Ok(gen_bounded_int(rng, 0, 500)),
        |&threshold| {
            let verdict = check_property_with(
                2,
                &options(0, 1000),
                Limits::default().max_steps(5),
                |rng| Ok(gen_bounded_int(rng, 501, 1000)),
                |&v, budget| slow_above(v, threshold, budget),
                shrink,
            );
            matches!(verdict, Verdict::Fail { failure_id, message }
                if failure_id == FID_TIMEOUT
                    && message.contains(&format!("minimal={}", threshold + 1)))
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_property_within_budget_passes() {
    let verdict = check_property_with(
        3,
        &options(0, 0),
        Limits::default().max_steps(10),
        |rng| Ok(gen_bounded_int(rng, 0, 10)),
        |&v, budget| {
            (0..v).for_each(|_| budget.tick());
            true
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn an_injected_clock_produces_property_timeout_and_ci_redacts_it() {
    let now = Cell::new(Duration::ZERO);
    let clock = || now.get();
    let limits = Limits::default().deadline(Deadline::new(Duration::from_secs(1), &clock));
    let ci = PbtOptions {
        is_ci: true,
        ..options(0, 0)
    };
    let (id, message) = failure(check_property_with(
        4,
        &ci,
        limits,
        |rng| Ok(gen_bounded_int(rng, 700, 700)),
        |_, _| {
            now.set(now.get() + Duration::from_secs(2));
            true
        },
        |c, _| (c, 0),
    ));
    assert_eq!(id, FID_TIMEOUT);
    assert!(!message.contains("700"), "{message}");
    assert!(message.contains("property timed out") && message.contains("repro-fnv:"));
}

/// Draws that are rejected `rejections` times and then succeed.
fn attempts_needed(max_retries: usize, rejections: usize, legacy: bool) -> Verdict {
    let calls = Cell::new(0);
    let gen = |_: &mut _| {
        calls.set(calls.get() + 1);
        if calls.get() <= rejections {
            Err(FID_EXHAUSTED.to_string())
        } else {
            Ok(1)
        }
    };
    let opts = PbtOptions {
        num_tests: 1,
        ..options(max_retries, 0)
    };
    if legacy {
        check_property(1, &opts, gen, |_: &i32| true, |c, _| (c, 0))
    } else {
        check_property_with(1, &opts, Limits::default(), gen, |_, _| true, |c, _| (c, 0))
    }
}

#[test]
fn max_retries_is_honoured_exactly() {
    assert_eq!(attempts_needed(3, 3, false), Verdict::Pass);
    assert_eq!(failure(attempts_needed(3, 4, false)).0, FID_EXHAUSTED);
    assert_eq!(failure(attempts_needed(0, 1, false)).0, FID_EXHAUSTED);
    // `check_property` redraws exactly as often as it is told to.
    assert_eq!(attempts_needed(3, 3, true), Verdict::Pass);
    assert_eq!(failure(attempts_needed(3, 4, true)).0, FID_EXHAUSTED);
    assert_eq!(failure(attempts_needed(0, 1, true)).0, FID_EXHAUSTED);
}

fn falsified_with(max_shrink_steps: usize) -> String {
    failure(check_property_with(
        42,
        &options(0, max_shrink_steps),
        Limits::default(),
        |rng| Ok(gen_bounded_int(rng, 0, 200)),
        |&v, _| v <= 50,
        shrink,
    ))
    .1
}

#[test]
fn max_shrink_steps_is_honoured() {
    assert!(falsified_with(0).contains("initial=55, best=55 after 0 shrink steps"));
    assert!(falsified_with(1).contains("best=54 after 1 shrink steps"));
    assert!(falsified_with(1000).contains("minimal=51 after 4 shrink steps"));
}

/// `check_property` is bounded by the same option: the generous shrinker asks
/// for four steps and is given only as many as the caller allowed.
#[test]
fn check_property_honours_max_shrink_steps() {
    for (budget, expected) in [
        (0, "initial=55, best=55 after 0 shrink steps"),
        (1, "best=54 after 1 shrink steps"),
        (1000, "minimal=51 after 4 shrink steps"),
    ] {
        let (_, message) = failure(check_property(
            42,
            &options(0, budget),
            |rng| Ok(gen_bounded_int(rng, 0, 200)),
            |&v| v <= 50,
            shrink,
        ));
        assert!(message.contains(expected), "{budget}: {message}");
    }
}

/// Fault: candidates time out while a counterexample is being shrunk. A
/// timeout is not the same failure, so the witness stays a real counterexample.
#[test]
fn fault_budget_exhaustion_during_shrinking_keeps_a_counterexample() {
    let (id, message) = failure(check_property_with(
        5,
        &options(0, 1000),
        Limits::default().max_steps(5),
        |rng| Ok(gen_bounded_int(rng, 900, 1000)),
        |&v, budget| {
            if v < 500 {
                for _ in 0..ESCAPE {
                    budget.tick();
                }
            }
            false
        },
        shrink,
    ));
    assert_eq!(id, FID_COUNTEREXAMPLE);
    assert!(message.contains("minimal=500"), "{message}");
}

#[test]
fn fault_a_swallowed_trip_is_still_property_timeout() {
    let (id, _) = failure(check_property_with(
        6,
        &options(0, 0),
        Limits::default().max_steps(0),
        |_| Ok(1),
        |_: &i32, budget| {
            let _ = catch_unwind(AssertUnwindSafe(|| budget.tick()));
            true
        },
        |c, _| (c, 0),
    ));
    assert_eq!(id, FID_TIMEOUT);
}

/// Fault: hostile panic payloads from the property and from the shrinker.
#[test]
fn fault_hostile_panic_payloads_give_typed_verdicts() {
    struct Bomb;
    impl Drop for Bomb {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                panic!("payload destructor");
            }
        }
    }
    let (id, _) = failure(check_property_with(
        7,
        &options(0, 10),
        Limits::default(),
        |_| Ok(1),
        |_: &i32, _| std::panic::panic_any(Bomb),
        |c, _| (c, 0),
    ));
    assert_eq!(id, FID_PANIC);
    let (id, message) = failure(check_property_with(
        8,
        &options(0, 10),
        Limits::default(),
        |_| Ok(9),
        |_: &i32, _| false,
        |_, _| std::panic::panic_any(Bomb),
    ));
    assert_eq!(id, FID_COUNTEREXAMPLE);
    assert!(message.contains("best=9 after 0 shrink steps"), "{message}");
}

/// A shrinker may return a value it never asked the predicate about. If the
/// property panics on it, the engine reports the original; it does not let the
/// panic out.
#[test]
fn fault_a_shrinker_returning_an_unvetted_panicking_value_is_contained() {
    let (id, message) = failure(check_property(
        9,
        &options(0, 10), // zero would not call the shrinker at all
        |_| Ok(9),
        |&v: &i32| {
            assert!(v != 1, "panics only on the unvetted value");
            false
        },
        |_, _| (1, 1),
    ));
    assert_eq!(id, FID_COUNTEREXAMPLE);
    assert!(message.contains("best=9 after 0 shrink steps"), "{message}");
}

/// A shrinker for a pair restarts `shrink_int` on each half, and each restart
/// first asks about the current witness. That is not a new step, so spending
/// the budget on the first half must not throw its progress away.
#[test]
fn a_spent_budget_keeps_progress_when_a_shrinker_restarts_on_the_witness() {
    let (_, message) = failure(check_property_with(
        1,
        &options(0, 1),
        Limits::default(),
        |_| Ok((40i128, 40i128)),
        |_, _| false,
        |(a, b), holds| {
            let (a, n) = shrink_int(a, 1, 0, 100, |a| holds(&(a, b)), 100);
            let (b, m) = shrink_int(b, 1, 0, 100, |b| holds(&(a, b)), 100);
            ((a, b), n + m)
        },
    ));
    assert!(
        message.contains("best=(1, 40) after 1 shrink steps"),
        "{message}"
    );
}

/// Every value prints alike, so none can be told from the witness.
#[derive(Clone)]
struct Opaque(u32);

impl std::fmt::Debug for Opaque {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opaque")
    }
}

/// Review finding L3: with a `Debug` that is not injective, the engine must
/// still bound how many candidates a shrinker can have accepted.
#[test]
fn a_non_injective_debug_cannot_bypass_max_shrink_steps() {
    const BUDGET: usize = 5;
    let accepted = Cell::new(0usize);
    let verdict = check_property_with(
        1,
        &options(0, BUDGET),
        Limits::default(),
        |_| Ok(Opaque(1000)),
        |_, _| false,
        |start, holds| {
            for n in 0..start.0 {
                if !holds(&Opaque(n)) {
                    accepted.set(accepted.get() + 1);
                }
            }
            (Opaque(0), 1000)
        },
    );
    assert_eq!(failure(verdict).0, FID_COUNTEREXAMPLE);
    // The budget, plus at most `BUDGET + 1` answers taken for re-asks.
    assert!(accepted.get() <= 2 * BUDGET + 1, "{}", accepted.get());
    assert!(accepted.get() >= BUDGET, "{}", accepted.get());
}

/// The stated invariant, over random starts and budgets, for the entry point
/// that used to ignore it: no more steps than allowed, and a witness that
/// still fails.
#[test]
fn property_check_property_never_exceeds_its_shrink_budget() {
    let verdict = check_property(
        15,
        &options(0, 1000),
        |rng| {
            let budget = gen_bounded_int(rng, 0, 8) as usize;
            Ok((gen_bounded_int(rng, 51, 1000), budget))
        },
        |&(start, budget)| {
            let (_, message) = failure(check_property(
                1,
                &options(0, budget),
                |_| Ok(start),
                |&v| v <= 50,
                shrink,
            ));
            let number = |after: &str| -> i128 {
                let rest = &message[message.find(after).expect("field") + after.len()..];
                let end = rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len());
                rest[..end].parse().expect("number")
            };
            let steps = number("after ");
            // `minimal=` is claimed exactly when the budget was not spent.
            let spent = steps >= budget as i128;
            let witness = number(if spent { "best=" } else { "minimal=" });
            steps <= budget as i128
                && spent != message.contains("minimal=")
                && (51..=start).contains(&witness)
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// How the run below is made to end.
#[derive(Clone, Copy, Debug)]
enum Ending {
    Holds,
    Falsified,
    TimedOut,
    Panics,
    GeneratorExhausted,
    GeneratorFails,
    NoCases,
}

/// Exhaustive over the runner's verdicts, in both privacy modes: every way a
/// run can end gives its own registered failure ID.
#[test]
fn every_ending_has_its_own_verdict_in_both_modes() {
    let table = [
        (Ending::Holds, None),
        (Ending::Falsified, Some(FID_COUNTEREXAMPLE)),
        (Ending::TimedOut, Some(FID_TIMEOUT)),
        (Ending::Panics, Some(FID_PANIC)),
        (Ending::GeneratorExhausted, Some(FID_EXHAUSTED)),
        (Ending::GeneratorFails, Some(FID_EXHAUSTED)),
        (Ending::NoCases, Some(FID_EXHAUSTED)),
    ];
    for is_ci in [false, true] {
        for (ending, expected) in table {
            let opts = PbtOptions {
                num_tests: usize::from(!matches!(ending, Ending::NoCases)),
                is_ci,
                ..options(2, 10)
            };
            let verdict = check_property_with(
                1,
                &opts,
                Limits::default().max_steps(1),
                |_| match ending {
                    Ending::GeneratorExhausted => Err(FID_EXHAUSTED.to_string()),
                    Ending::GeneratorFails => Err("broken".to_string()),
                    _ => Ok(4i128),
                },
                |_, budget| match ending {
                    Ending::Falsified => false,
                    Ending::TimedOut => loop {
                        budget.tick();
                    },
                    Ending::Panics => panic!("property"),
                    _ => true,
                },
                shrink,
            );
            let found = match &verdict {
                Verdict::Pass => None,
                Verdict::Fail { failure_id, .. } => Some(&**failure_id),
            };
            assert_eq!(found, expected, "{ending:?} is_ci={is_ci}: {verdict:?}");
        }
    }
}

/// A shrinker that restarts more often than the free re-asks allow ends in its
/// own assertion. The engine still holds the last candidate it accepted.
#[test]
fn fault_running_out_of_free_re_asks_keeps_the_last_accepted_candidate() {
    let (_, message) = failure(check_property_with(
        1,
        &options(0, 1),
        Limits::default(),
        |_| Ok(40i128),
        |_, _| false,
        |mut value, holds| {
            let mut steps = 0;
            for _ in 0..10 {
                let (next, n) = shrink_int(value, 1, 0, 100, |v| holds(&v), 100);
                value = next;
                steps += n;
            }
            (value, steps)
        },
    ));
    assert!(message.contains("best=1 after 1 shrink steps"), "{message}");
}

/// The same fallback for a shrinker that panics, or returns a passing value,
/// after it has had a candidate accepted.
#[test]
fn fault_a_broken_shrinker_keeps_the_last_accepted_candidate() {
    for panics in [true, false] {
        let (_, message) = failure(check_property_with(
            1,
            &options(0, 100),
            Limits::default(),
            |_| Ok(40i128),
            |&v, _| v == 0,
            |_, holds| {
                assert!(!holds(&7));
                assert!(!panics, "shrinker fault");
                (0, 3)
            },
        ));
        assert!(
            message.contains("best=7 after 1 shrink steps"),
            "{panics}: {message}"
        );
    }
}

/// CI mode says a shrink was cut too, and still prints no value.
#[test]
fn ci_mode_says_when_shrinking_was_cut() {
    let ci = |budget| {
        let opts = PbtOptions {
            is_ci: true,
            ..options(0, budget)
        };
        failure(check_property(
            42,
            &opts,
            |rng| Ok(gen_bounded_int(rng, 0, 200)),
            |&v| v <= 50,
            shrink,
        ))
        .1
    };
    assert!(ci(1).contains("cut at the budget"), "{}", ci(1));
    assert!(!ci(1000).contains("cut at the budget"), "{}", ci(1000));
}

/// A property that panics part way down stops the shrinker before it is done,
/// so what it had reached is the best so far and not a minimum.
#[test]
fn a_shrink_aborted_by_a_panic_is_not_called_minimal() {
    for is_ci in [false, true] {
        let opts = PbtOptions {
            is_ci,
            ..options(0, 1000)
        };
        let (_, message) = failure(check_property(
            1,
            &opts,
            |_| Ok(100i128),
            |&v| {
                assert!(v != 60, "panics at 60");
                v <= 50
            },
            |mut value, holds| {
                let mut steps = 0;
                while !holds(&(value - 1)) {
                    value -= 1;
                    steps += 1;
                }
                (value, steps)
            },
        ));
        assert!(message.contains("shrinking aborted"), "{message}");
        assert!(!message.contains("minimal="), "{message}");
        assert_eq!(message.contains("best=61 after 39"), !is_ci, "{message}");
    }
}

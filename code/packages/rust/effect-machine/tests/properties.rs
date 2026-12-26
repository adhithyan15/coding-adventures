//! The numbered properties of the outbox and the blocking driver (PRN32
//! section 13, EM-P1 to EM-P5 and EM-P7; EM-P6 is in `table_totality.rs`), each run by
//! the property engine with a fixed seed, once against the real code and once
//! against a deliberately broken mutant that the property must reject.

mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use effect_machine::{run_blocking, Driver, EffectId, End, Lapsed, Machine, Outbox};
use mono_clock::Ticks;
use support::{Host, In, Job, Jobs, Note, Reply, Run};

const SEED: u64 = 0x0E55_0001;

/// `is_ci: true` makes failures report a digest, never the generated input.
fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: 1_000,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn real(j: &mut Jobs, h: &mut Host, o: &mut Outbox<Job, Note>, first: In, max: usize) -> End {
    run_blocking(j, h, o, first, max)
}

// --- Mutant loops ----------------------------------------------------------
//
// A copy of the driver written against the public API, with what the real one
// keeps in private fields kept in the host. With no flaw it passes every
// property (`the_replica_without_a_flaw_passes`), so each mutant differs from
// a sound loop by exactly the one flaw it names. It does not model unwinding
// in the clock, the sink or the wait; `faults.rs` injects those.

#[derive(Clone, Copy)]
struct Flaws {
    /// Sends a job in doubt a second time.
    retries_unknown: bool,
    /// Performs one more effect than the budget can answer.
    overruns: bool,
    /// Always prefers a due timer.
    due_first: bool,
    /// Forgets a wake-up the host returned early from.
    forgets_early: bool,
    /// Performs queued effects whose deadline has passed.
    skips_expired: bool,
    /// Takes a result that came back at or after the deadline as in time.
    accepts_late: bool,
}

const SOUND: Flaws = Flaws {
    retries_unknown: false,
    overruns: false,
    due_first: false,
    forgets_early: false,
    skips_expired: false,
    accepts_late: false,
};

fn flawed(
    flaws: Flaws,
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    first: In,
    max: usize,
) -> End {
    let mut input = first;
    let mut reports = false;
    for step in 1..=max {
        let now = h.now();
        j.handle(input, now, o);
        if std::mem::take(&mut reports) {
            h.replica_in_flight = None;
        }
        for note in o.take_events() {
            h.event(&note);
        }
        if step == max && !flaws.overruns {
            let idle = o.queued_effects() == 0 && o.wake().is_none();
            return if idle && h.replica_in_flight.is_none() {
                End::Idle
            } else {
                End::OutOfSteps
            };
        }
        let now = h.now();
        let due = o.wake().is_some_and(|at| at <= now);
        let effects_turn = !flaws.due_first && h.replica_jumped && o.queued_effects() > 0;
        input = if let Some(id) = h.replica_in_flight {
            reports = true;
            In::Lapsed(Lapsed::InDoubt { id, late: None })
        } else if due && !effects_turn {
            h.replica_jumped = o.queued_effects() > 0;
            let timer = h.wait_until(now);
            o.take_wake();
            timer
        } else if let Some((id, _)) = (!flaws.skips_expired)
            .then(|| o.take_expired(now))
            .flatten()
        {
            h.replica_jumped = false;
            In::Lapsed(Lapsed::NotStarted { id })
        } else if let Some((id, job)) = o.next_effect() {
            h.replica_jumped = false;
            h.replica_in_flight = Some(id);
            let mut result = h.perform(id, job);
            if flaws.retries_unknown && matches!(result, In::Done(_, Reply::Unknown)) {
                result = h.perform(id, job);
            }
            reports = true;
            if !flaws.accepts_late && h.now() >= job.deadline {
                let late = Some(Box::new(result));
                In::Lapsed(Lapsed::InDoubt { id, late })
            } else {
                result
            }
        } else if let Some(at) = o.wake() {
            let timer = h.wait_until(at);
            o.take_wake();
            if h.now() < at && !flaws.forgets_early {
                o.wake_at(at);
            }
            timer
        } else {
            return End::Idle;
        };
    }
    End::OutOfSteps
}

#[test]
fn the_replica_without_a_flaw_passes() {
    let replica: Run = |j, h, o, i, m| flawed(SOUND, j, h, o, i, m);
    for property in [em_p2, em_p3, em_p4, em_p5, em_p7] {
        assert_eq!(property(replica), Verdict::Pass);
    }
}

// --- EM-P1 ----------------------------------------------------------------

/// Issues and drains effects as the script says, returning the ids handed out.
type Issue = fn(&[u8]) -> Vec<EffectId>;

/// EM-P1: ids strictly increase and effects leave oldest first.
fn em_p1(issue: Issue) -> Verdict {
    check(
        |rng| {
            (0..rng.bounded(24))
                .map(|_| rng.bounded(4) as u8)
                .collect::<Vec<_>>()
        },
        move |script| issue(script).windows(2).all(|w| w[0] < w[1]),
    )
}

/// Drains in every way there is; the returned ids are in the order they left.
fn drain_script(script: &[u8], restarts: bool) -> Vec<EffectId> {
    let mut out: Outbox<(), ()> = Outbox::new();
    let mut left = Vec::new();
    for op in script {
        match op {
            0 | 1 => {
                out.effect(());
            }
            2 => left.extend(out.next_effect().map(|(id, _)| id)),
            _ => {
                left.extend(out.take_effects().into_iter().map(|(id, _)| id));
                if restarts {
                    out = Outbox::new();
                }
            }
        }
    }
    left.extend(out.take_effects().into_iter().map(|(id, _)| id));
    left
}

#[test]
fn em_p1_ids_increase_and_effects_are_first_in_first_out() {
    assert_eq!(em_p1(|s| drain_script(s, false)), Verdict::Pass);
    // Mutant: an outbox restarted without `starting_after` reuses ids.
    assert_ne!(em_p1(|s| drain_script(s, true)), Verdict::Pass);
}

// --- EM-P2 and EM-P3 ------------------------------------------------------

#[derive(Debug, Clone)]
struct Trouble {
    jobs: u32,
    budgets: Vec<usize>,
    unknown_at: Vec<usize>,
    panic_at: Option<usize>,
    gives_up: u32,
}

fn trouble(rng: &mut SplitMix64) -> Trouble {
    Trouble {
        jobs: rng.bounded(5) as u32,
        budgets: (0..1 + rng.bounded(6))
            .map(|_| 1 + rng.bounded(6) as usize)
            .collect(),
        unknown_at: (0..rng.bounded(3))
            .map(|_| rng.bounded(5) as usize)
            .collect(),
        panic_at: (rng.bounded(3) == 0).then(|| rng.bounded(4) as usize),
        gives_up: rng.bounded(3) as u32,
    }
}

/// EM-P2: whatever goes wrong and however the budget is cut up, the driver
/// sends each effect at most once, in the order asked for.
fn em_p2(run: Run) -> Verdict {
    check(trouble, move |t| {
        let mut jobs = Jobs {
            deadline: Some(Ticks(7)),
            ..Jobs::default()
        };
        let mut host = Host {
            unknown_at: t.unknown_at.clone(),
            panic_at: t.panic_at,
            gives_up: t.gives_up,
            ..Host::default()
        };
        let mut out = Outbox::new();
        let mut input = In::Start(t.jobs);
        for &budget in t.budgets.iter().chain(&[100]) {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                run(&mut jobs, &mut host, &mut out, input.clone(), budget)
            }));
            input = In::Timer;
        }
        host.performed.windows(2).all(|w| w[0].0 < w[1].0)
            && (0..t.jobs).all(|job| host.copies_of(job) <= 1)
    })
}

#[test]
fn em_p2_no_effect_is_sent_twice() {
    assert_eq!(em_p2(real), Verdict::Pass);
    assert_ne!(
        em_p2(|j, h, o, i, m| flawed(
            Flaws {
                retries_unknown: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
}

/// EM-P3: one call handles at most `max` inputs, and never sends an effect
/// whose answer it could not hand over.
fn em_p3(run: Run) -> Verdict {
    check(
        |rng| {
            (
                rng.bounded(8) as u32,
                rng.bounded(12) as usize,
                rng.bounded(2) == 1,
            )
        },
        move |&(n, max, storm)| {
            let mut jobs = Jobs {
                storm,
                ..Jobs::default()
            };
            let mut host = Host::default();
            run(&mut jobs, &mut host, &mut Outbox::new(), In::Start(n), max);
            jobs.handled <= max && host.performed.len() <= max.saturating_sub(1)
        },
    )
}

#[test]
fn em_p3_work_is_bounded_by_the_budget() {
    assert_eq!(em_p3(real), Verdict::Pass);
    assert_ne!(
        em_p3(|j, h, o, i, m| flawed(
            Flaws {
                overruns: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
}

// --- EM-P4 ----------------------------------------------------------------

/// EM-P4: a waiting effect goes after at most one more due timer, so `n` jobs
/// are all sent within `2n + 1` inputs of the driver's choosing, even in a
/// timer storm and however the steps are lent out.
fn em_p4(run: Run) -> Verdict {
    check(
        |rng| (rng.bounded(6) as u32, 2 + rng.bounded(5) as usize),
        move |&(n, budget)| {
            let mut jobs = Jobs {
                storm: true,
                ..Jobs::default()
            };
            let (mut host, mut out) = (Host::default(), Outbox::new());
            let mut input = In::Start(n);
            let mut calls = 0;
            // Count the inputs the driver chose: each call's first input is the
            // caller's own. A loop that starves gives up after many calls.
            while jobs.handled - calls < 2 * n as usize + 1 && calls < 100 {
                run(&mut jobs, &mut host, &mut out, input, budget);
                input = In::Timer;
                calls += 1;
            }
            (0..n).all(|job| host.copies_of(job) == 1)
        },
    )
}

#[test]
fn em_p4_timers_cannot_starve_effects() {
    assert_eq!(em_p4(real), Verdict::Pass);
    assert_ne!(
        em_p4(|j, h, o, i, m| flawed(
            Flaws {
                due_first: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
}

// --- EM-P5 ----------------------------------------------------------------

/// EM-P5: a run does not end `Idle` while a deadline it was given is still
/// ahead, and the machine never sees it early.
fn em_p5(run: Run) -> Verdict {
    check(
        |rng| {
            (
                rng.bounded(1 << 20),
                rng.bounded(5) as u32,
                rng.bounded(4) as u32,
            )
        },
        move |&(at, gives_up, n)| {
            let mut jobs = Jobs {
                deadline: Some(Ticks(at)),
                ..Jobs::default()
            };
            let mut host = Host {
                gives_up,
                ..Host::default()
            };
            let end = run(&mut jobs, &mut host, &mut Outbox::new(), In::Start(n), 100);
            let seen_on_time = jobs.deadline_seen.is_some_and(|now| now >= Ticks(at));
            end == End::Idle && seen_on_time
        },
    )
}

#[test]
fn em_p5_a_wake_up_is_not_forgotten() {
    assert_eq!(em_p5(real), Verdict::Pass);
    assert_ne!(
        em_p5(|j, h, o, i, m| flawed(
            Flaws {
                forgets_early: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
}

// --- EM-P7 ----------------------------------------------------------------

/// EM-P7: no effect leaves at or after its deadline, and each one ends in
/// exactly one report: done, needs a person, or not done.
fn em_p7(run: Run) -> Verdict {
    check(
        |rng| {
            (
                rng.bounded(5) as u32,
                rng.bounded(6),
                rng.bounded(4),
                1 + rng.bounded(5) as usize,
                (rng.bounded(3) == 0).then(|| rng.bounded(4) as usize),
            )
        },
        move |&(n, within, takes, budget, panic_at)| {
            let mut jobs = Jobs {
                within: Some(Duration::from_micros(within)),
                ..Jobs::default()
            };
            let mut host = Host {
                takes: Duration::from_micros(takes),
                panic_at,
                ..Host::default()
            };
            let mut out = Outbox::new();
            let mut input = In::Start(n);
            for budget in [budget, budget, 100, 100] {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    run(&mut jobs, &mut host, &mut out, input.clone(), budget)
                }));
                input = In::Timer;
            }
            // Asked at tick 0, so `Wait::after` puts the deadline here.
            let deadline = Ticks(if within == 0 { 0 } else { within + 1 });
            // A job that came back at or after it may only go to a person.
            let lasts = Duration::from_micros(takes.max(1));
            let late_ones_are_doubted =
                host.left_at.iter().zip(&host.performed).all(|(at, sent)| {
                    at.saturating_add(lasts) < deadline
                        || host.notes.contains(&Note::NeedsPerson(sent.1))
                });
            late_ones_are_doubted
                && host.left_at.iter().all(|&at| at < deadline)
                && jobs.outstanding.is_empty()
                && (0..n).all(|job| {
                    let about = |note: &&Note| {
                        matches!(note, Note::Done(j) | Note::NeedsPerson(j) | Note::NotDone(j) if *j == job)
                    };
                    host.notes.iter().filter(about).count() == 1
                })
        },
    )
}

#[test]
fn em_p7_deadlines_are_enforced_and_every_effect_is_reported() {
    assert_eq!(em_p7(real), Verdict::Pass);
    // Mutant: queued effects are sent however late.
    assert_ne!(
        em_p7(|j, h, o, i, m| flawed(
            Flaws {
                skips_expired: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
    // Mutant: a late result counts as in time.
    assert_ne!(
        em_p7(|j, h, o, i, m| flawed(
            Flaws {
                accepts_late: true,
                ..SOUND
            },
            j,
            h,
            o,
            i,
            m
        )),
        Verdict::Pass
    );
}

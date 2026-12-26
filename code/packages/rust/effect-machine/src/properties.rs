//! The numbered properties of the outbox and the blocking driver (PRN32
//! section 13, EM-P1 to EM-P5 and EM-P11; EM-P6 is in `table_totality.rs`), each run by
//! the property engine with a fixed seed, once against the real code and once
//! against a deliberately broken mutant that the property must reject.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use crate::test_support::{Host, In, Job, Jobs, Note, Run};
use crate::{run_blocking, EffectId, End, Flaw, Outbox};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use mono_clock::Ticks;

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

// --- Mutant loops ----------------------------------------------------------
//
// Each mutant is the real loop with one deliberate defect switched on (the
// private field only unit tests have), so it differs from it by exactly that.

fn real(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    run_blocking(j, h, o, f, m)
}

fn extra_step(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    o.flaw = Some(Flaw::ExtraStep);
    run_blocking(j, h, o, f, m)
}

fn due_first(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    o.flaw = Some(Flaw::DueFirst);
    run_blocking(j, h, o, f, m)
}

fn forgets_early(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    o.flaw = Some(Flaw::ForgetsEarly);
    run_blocking(j, h, o, f, m)
}

fn skips_expired(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    o.flaw = Some(Flaw::SkipsExpired);
    run_blocking(j, h, o, f, m)
}

fn accepts_late(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    o.flaw = Some(Flaw::AcceptsLate);
    run_blocking(j, h, o, f, m)
}

/// The one defect that is the host's: it sends a job in doubt again.
fn retrying_host(
    j: &mut Jobs,
    h: &mut Host,
    o: &mut Outbox<Job, Note>,
    f: &mut Option<In>,
    m: usize,
) -> End {
    h.retries_unknown = true;
    run_blocking(j, h, o, f, m)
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
                run(
                    &mut jobs,
                    &mut host,
                    &mut out,
                    &mut Some(input.clone()),
                    budget,
                )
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
    assert_ne!(em_p2(retrying_host), Verdict::Pass);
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
            run(
                &mut jobs,
                &mut host,
                &mut Outbox::new(),
                &mut Some(In::Start(n)),
                max,
            );
            jobs.handled <= max && host.performed.len() <= max.saturating_sub(1)
        },
    )
}

#[test]
fn em_p3_work_is_bounded_by_the_budget() {
    assert_eq!(em_p3(real), Verdict::Pass);
    assert_ne!(em_p3(extra_step), Verdict::Pass);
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
                run(&mut jobs, &mut host, &mut out, &mut Some(input), budget);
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
    assert_ne!(em_p4(due_first), Verdict::Pass);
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
            let end = run(
                &mut jobs,
                &mut host,
                &mut Outbox::new(),
                &mut Some(In::Start(n)),
                100,
            );
            let seen_on_time = jobs.deadline_seen.is_some_and(|now| now >= Ticks(at));
            end == End::Idle && seen_on_time
        },
    )
}

#[test]
fn em_p5_a_wake_up_is_not_forgotten() {
    assert_eq!(em_p5(real), Verdict::Pass);
    assert_ne!(em_p5(forgets_early), Verdict::Pass);
}

// --- EM-P11 ----------------------------------------------------------------

/// EM-P11: no effect leaves at or after its deadline, and each one ends in
/// exactly one report: done, needs a person, or not done.
fn em_p11(run: Run) -> Verdict {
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
                    run(
                        &mut jobs,
                        &mut host,
                        &mut out,
                        &mut Some(input.clone()),
                        budget,
                    )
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
fn em_p11_deadlines_are_enforced_and_every_effect_is_reported() {
    assert_eq!(em_p11(real), Verdict::Pass);
    // Mutant: queued effects are sent however late.
    assert_ne!(em_p11(skips_expired), Verdict::Pass);
    // Mutant: a late result counts as in time.
    assert_ne!(em_p11(accepts_late), Verdict::Pass);
}

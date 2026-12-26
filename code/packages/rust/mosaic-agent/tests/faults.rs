//! The fault plan: the audit sink, the host, the clock and a tree at its
//! limits.

mod common;

use common::*;
use mosaic_agent::*;
use mosaic_kit::authored_name;
use mosaic_semantics::{ActionKind, Limits, Node, NodeId};

use ActionKind::{Focus, Invoke};

#[test]
fn no_record_no_action_and_no_reason() {
    let (host, save) = one_button();
    let (mut ui, _, audit) = surface(host);
    let mut all = grant(full());
    audit.fail_write.set(true);
    // Allowed, stale and out of grant cannot be told apart.
    for (target, action) in [
        (save, Invoke),
        (save, Focus),
        (NodeId::from_parts(1, 99, 0), Invoke),
        (save, ActionKind::Toggle),
    ] {
        assert_eq!(ui.act(&mut all, target, action), Err(ActFault::Unrecorded));
    }
    assert_eq!(ui.snapshot(&mut all), Err(SnapshotRefusal::Unrecorded));
    assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    audit.fail_write.set(false);
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Done));
}

#[test]
fn a_lost_outcome_leaves_the_record_started() {
    let (host, save) = one_button();
    let (mut ui, _, audit) = surface(host);
    audit.fail_finish.set(true);
    assert_eq!(
        ui.act(&mut grant(full()), save, Invoke),
        Err(ActFault::OutcomeUnrecorded)
    );
    assert_eq!(ui.host().sent.len(), 1);
    assert_eq!(audit.outcomes(), [Recorded::Started]);
}

#[test]
fn a_failing_host_is_recorded_and_not_retried() {
    for action in [Invoke, Focus] {
        let (mut host, save) = one_button();
        host.refuse = true;
        let (mut ui, _, audit) = surface(host);
        let mut all = grant(full());
        assert_eq!(ui.act(&mut all, save, action), Err(ActFault::Host));
        assert_eq!(audit.outcomes(), [Recorded::HostFailed]);
        ui.host_mut().refuse = false;
        assert!(ui.host().sent.is_empty() && ui.host().focused.is_empty());
    }
}

#[test]
fn a_broken_clock_means_nothing_happens_and_says_so() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut spec = full();
    spec.budget.acts = 1;
    let mut one = grant(spec);
    clock.broken.set(true);
    assert_eq!(ui.act(&mut one, save, Invoke), Err(ActFault::Clock));
    assert_eq!(ui.snapshot(&mut one), Err(SnapshotRefusal::Clock));
    assert!(ui.host().sent.is_empty());
    let records = audit.records.borrow().clone();
    assert!(records
        .iter()
        .all(|r| r.outcome == Recorded::ClockFailed && r.at_millis.is_none()));
    // The second failure of one outage is counted, not written.
    assert_eq!(records.len(), 1);
    audit.fail_write.set(true);
    assert_eq!(ui.act(&mut one, save, Invoke), Err(ActFault::Clock));
    // Nothing was spent while the clock was down.
    clock.broken.set(false);
    audit.fail_write.set(false);
    assert_eq!(ui.act(&mut one, save, Invoke), Ok(ActOutcome::Done));
}

#[test]
fn the_ends_of_time() {
    let (host, save) = one_button();
    let (mut ui, clock, _) = surface(host);
    let mut spec = full();
    spec.budget.acts = 1;
    spec.budget.window_millis = u64::MAX;
    spec.expires_at_millis = u64::MAX;
    let mut one = grant(spec);
    clock.now.set(u64::MAX - 1);
    assert_eq!(ui.act(&mut one, save, Invoke), Ok(ActOutcome::Done));
    assert_eq!(
        ui.act(&mut one, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
    // The last instant is past every expiry, and refills nothing.
    clock.now.set(u64::MAX);
    assert_eq!(
        ui.act(&mut one, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
    let mut fresh = grant(full());
    assert_eq!(ui.act(&mut fresh, save, Invoke), Ok(ActOutcome::OutOfGrant));
}

/// A screen of the tree's full node limit, and one as deep as it may be: the
/// surface answers, within its size budget, on an ordinary test thread.
#[test]
fn a_tree_at_its_limits() {
    let limits = Limits::default();
    let mut host = Host::new(1, limits);
    let mut at = host.root();
    for _ in 1..limits.max_depth - 1 {
        at = host.group(at);
    }
    let deep = host.button(at, Node::button(authored_name!("Deep")), "onDeep");
    while host.tree.len() < limits.max_nodes as usize {
        let root = host.root();
        host.add(root, Node::button(authored_name!("Wide")));
    }
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    let view = ui.snapshot(&mut all).unwrap();
    assert_eq!(view.nodes.len(), limits.max_nodes as usize);
    assert_eq!(ui.act(&mut all, deep, Invoke), Ok(ActOutcome::Done));
    let mut spec = full();
    spec.budget.max_snapshot_nodes = limits.max_nodes as usize - 1;
    assert_eq!(
        ui.snapshot(&mut grant(spec)),
        Err(SnapshotRefusal::TooLarge)
    );
}

#[test]
fn an_empty_tree_and_debug_output() {
    let (mut host, save) = one_button();
    let root = host.root();
    host.tree.remove(root).unwrap();
    let (mut ui, _, _) = surface(host);
    let mut all = grant(full());
    assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::OutOfGrant));
    assert_eq!(ui.snapshot(&mut all), Err(SnapshotRefusal::OutOfGrant));
    assert!(format!("{ui:?}").starts_with("AgentSurface"));
    for fault in [
        ActFault::Unrecorded,
        ActFault::Clock,
        ActFault::Host,
        ActFault::OutcomeUnrecorded,
    ] {
        assert!(!fault.to_string().is_empty());
    }
    for refusal in [
        SnapshotRefusal::BudgetExceeded,
        SnapshotRefusal::OutOfGrant,
        SnapshotRefusal::TooLarge,
        SnapshotRefusal::Unrecorded,
        SnapshotRefusal::Clock,
    ] {
        assert!(!refusal.to_string().is_empty());
    }
    assert!(!GrantError::EmptyWindow.to_string().is_empty());
    assert!(!GrantError::BudgetTooLarge.to_string().is_empty());
}

fn suppressed(audit: &Audit) -> Vec<u64> {
    audit
        .records
        .borrow()
        .iter()
        .map(|r| r.suppressed.total())
        .collect()
}

/// Review L3: a flood cannot write without limit. The first refusal of each
/// kind in a window is recorded and the rest are counted.
#[test]
fn a_flood_leaves_a_bounded_number_of_records() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut spec = full();
    spec.budget.acts = 2;
    spec.budget.snapshots = 1;
    spec.budget.window_millis = 100;
    let mut slow = grant(spec);
    for _ in 0..2 {
        ui.act(&mut slow, save, Invoke).unwrap();
    }
    assert!(ui.snapshot(&mut slow).is_ok());
    for _ in 0..5_000 {
        assert_eq!(
            ui.act(&mut slow, save, Invoke),
            Ok(ActOutcome::BudgetExceeded)
        );
        assert_eq!(ui.snapshot(&mut slow), Err(SnapshotRefusal::BudgetExceeded));
    }
    // Three admitted, and one refusal of each kind. The second refusal to be
    // recorded carried the count so far: none.
    assert_eq!(suppressed(&audit), [0; 5]);
    // The next record says what was left out.
    clock.now.set(101);
    assert_eq!(ui.act(&mut slow, save, Invoke), Ok(ActOutcome::Done));
    assert_eq!(suppressed(&audit)[5], 9_998);
    // And the count starts again; so does recording, a window later.
    ui.act(&mut slow, save, Invoke).unwrap();
    for _ in 0..3 {
        ui.act(&mut slow, save, Invoke).unwrap();
    }
    assert_eq!(audit.records.borrow().len(), 8);
    assert_eq!(suppressed(&audit)[6..], [0, 0]);
}

/// A broken clock is recorded once in a window.
#[test]
fn a_broken_clock_is_recorded_once() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut all = grant(full());
    for round in 0..2 {
        clock.broken.set(true);
        for _ in 0..100 {
            assert_eq!(ui.act(&mut all, save, Invoke), Err(ActFault::Clock));
            assert_eq!(ui.snapshot(&mut all), Err(SnapshotRefusal::Clock));
        }
        clock.broken.set(false);
        // A window passes before the clock is read again, so the next outage
        // is a window after this one.
        clock.now.set(clock.now.get() + 1_000);
        assert_eq!(ui.act(&mut all, save, Invoke), Ok(ActOutcome::Done));
        assert_eq!(audit.records.borrow().len(), 2 * (round + 1));
        assert_eq!(suppressed(&audit)[2 * round + 1], 199);
    }
}

/// A refusal is only folded away once one like it is really in the log.
#[test]
fn nothing_is_folded_into_a_record_that_was_not_written() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut spec = full();
    spec.budget.acts = 0;
    let mut none = grant(spec);
    audit.fail_write.set(true);
    for _ in 0..3 {
        assert_eq!(ui.act(&mut none, save, Invoke), Err(ActFault::Unrecorded));
    }
    audit.fail_write.set(false);
    assert_eq!(
        ui.act(&mut none, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
    assert_eq!(
        ui.act(&mut none, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
    // A count survives a failed write and is reported once.
    audit.fail_write.set(true);
    clock.now.set(2_000);
    assert_eq!(ui.act(&mut none, save, Invoke), Err(ActFault::Unrecorded));
    audit.fail_write.set(false);
    assert_eq!(
        ui.act(&mut none, save, Invoke),
        Ok(ActOutcome::BudgetExceeded)
    );
    assert_eq!(suppressed(&audit), [0, 1]);
}

/// A clock that goes back is visible in the log, though nothing is judged by
/// the earlier time.
#[test]
fn a_clock_regression_is_on_the_record() {
    let (host, save) = one_button();
    let (mut ui, clock, audit) = surface(host);
    let mut all = grant(full());
    for now in [500, 7, 600] {
        clock.now.set(now);
        ui.act(&mut all, save, Invoke).unwrap();
        ui.snapshot(&mut all).unwrap();
    }
    let times: Vec<_> = audit
        .records
        .borrow()
        .iter()
        .map(|r| (r.at_millis, r.clock_millis))
        .collect();
    let at = |judged, read| (Some(judged), Some(read));
    assert_eq!(
        times,
        [
            at(500, 500),
            at(500, 500),
            at(500, 7),
            at(500, 7),
            at(600, 600),
            at(600, 600)
        ]
    );
}

/// A clock that fails every second time it is read, and otherwise says how
/// many times it has been: time passes through many budget windows.
#[derive(Clone, Default)]
struct Flapping(std::rc::Rc<std::cell::Cell<u64>>);

impl AgentClock for Flapping {
    fn now_millis(&mut self) -> Result<u64, ClockFault> {
        let reads = self.0.get() + 1;
        self.0.set(reads);
        if reads.is_multiple_of(2) {
            Err(ClockFault)
        } else {
            Ok(reads)
        }
    }
}

/// Re-review LOW-2: a clock that comes and goes does not write without limit,
/// and no request goes uncounted.
#[test]
fn a_flapping_clock_leaves_a_bounded_number_of_records() {
    let (host, save) = one_button();
    let audit = Audit::default();
    let clock = Flapping::default();
    let mut ui = AgentSurface::new(host, clock.clone(), audit.clone());
    let mut spec = full();
    spec.budget.acts = 0;
    let window = spec.budget.window_millis;
    let mut none = grant(spec);
    for _ in 0..10_000 {
        let _ = ui.act(&mut none, save, Invoke);
    }
    let windows = clock.0.get().div_ceil(window);
    assert!(windows > 5, "{windows}");
    // At most one budget refusal and one clock failure in each window.
    let records = audit.records.borrow();
    let written = records.len() as u64;
    assert!(written > windows && written <= 2 * windows, "{written}");
    let counted: u64 = records.iter().map(|r| r.suppressed.total()).sum();
    assert_eq!(written + counted + none.close().total(), 10_000);
}

/// Re-review INFO-6: what was folded is told apart by kind, and closing a
/// grant hands back what no record carried.
#[test]
fn closing_a_grant_returns_the_counts_by_kind() {
    let (host, save) = one_button();
    let audit = Audit::default();
    let clock = Clock::default();
    let mut ui = AgentSurface::new(host, clock.clone(), audit.clone());
    let mut spec = full();
    spec.budget.acts = 0;
    spec.budget.snapshots = 0;
    let mut none = grant(spec);
    for _ in 0..3 {
        let _ = ui.act(&mut none, save, Invoke);
    }
    for _ in 0..5 {
        let _ = ui.snapshot(&mut none);
    }
    clock.broken.set(true);
    for _ in 0..8 {
        let _ = ui.act(&mut none, save, Invoke);
    }
    // Each record written took what was pending with it.
    let reported: Vec<Suppressed> = audit
        .records
        .borrow()
        .iter()
        .map(|r| r.suppressed)
        .collect();
    let acts = Suppressed {
        act_budget: 2,
        ..Suppressed::default()
    };
    let snapshots = Suppressed {
        snapshot_budget: 4,
        ..Suppressed::default()
    };
    assert_eq!(
        reported,
        [Suppressed::default(), acts, snapshots],
        "act refusal, snapshot refusal, clock failure"
    );
    let left = none.close();
    assert_eq!(
        left,
        Suppressed {
            clock: 7,
            ..Suppressed::default()
        }
    );
    assert_eq!(left.total(), 7);
}

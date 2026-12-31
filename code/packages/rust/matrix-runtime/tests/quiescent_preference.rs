use matrix_runtime::{
    FeasiblePlacement, PlacementEvent, PlacementId, PlacementPhase, PlacementPreference,
    PlacementWork, PreferenceError, PreferencePolicy, PreferenceReason,
};
use std::num::NonZeroU32;

fn policy(basis_points: u16, wins: u32) -> PreferencePolicy {
    PreferencePolicy {
        minimum_improvement_basis_points: basis_points,
        consecutive_wins: NonZeroU32::new(wins).unwrap(),
    }
}

fn candidate(id: u64, observed_ns: u64) -> FeasiblePlacement {
    FeasiblePlacement {
        id: PlacementId(id),
        observed_ns,
    }
}

fn boundary(
    controller: &mut PlacementPreference,
    choices: &[FeasiblePlacement],
) -> (PlacementId, PreferenceReason) {
    let pin = controller.admit(PlacementWork::Inference, choices).unwrap();
    controller
        .report(&pin.ticket, PlacementEvent::ComputeCompleted)
        .unwrap();
    (pin.id, pin.reason)
}

#[test]
fn optimizer_pin_survives_capacity_shrink_and_indeterminate_disposition() {
    let mut controller = PlacementPreference::new(policy(1_000, 3)).unwrap();
    let cpu = candidate(0, 100);
    let mixed = candidate(1, 80);
    let gpu = candidate(2, 20);
    let pin = controller
        .admit(PlacementWork::Optimizer, &[cpu, mixed, gpu])
        .unwrap();
    assert_eq!((pin.id, pin.reason), (gpu.id, PreferenceReason::Initial));
    let computing = controller.status();

    assert_eq!(
        controller
            .admit(PlacementWork::Inference, &[cpu, cpu])
            .unwrap_err(),
        PreferenceError::Busy
    );
    assert_eq!(
        controller.report(&pin.ticket, PlacementEvent::OptimizerCommitted),
        Err(PreferenceError::InvalidEvent {
            phase: PlacementPhase::Computing,
            event: PlacementEvent::OptimizerCommitted,
        })
    );
    assert_eq!(controller.status(), computing);

    controller
        .report(&pin.ticket, PlacementEvent::ComputeCompleted)
        .unwrap();
    let awaiting = controller.status();
    assert_eq!(
        (awaiting.phase, awaiting.pinned),
        (PlacementPhase::AwaitingOptimizer, Some(gpu.id))
    );
    assert_eq!(
        controller.admit(PlacementWork::Inference, &[]).unwrap_err(),
        PreferenceError::Busy
    );
    assert_eq!(
        controller.report(&pin.ticket, PlacementEvent::ComputeAborted),
        Err(PreferenceError::InvalidEvent {
            phase: PlacementPhase::AwaitingOptimizer,
            event: PlacementEvent::ComputeAborted,
        })
    );
    assert_eq!(controller.status(), awaiting);

    controller
        .report(&pin.ticket, PlacementEvent::OptimizerAborted)
        .unwrap();
    assert_eq!(controller.status().phase, PlacementPhase::Idle);
    assert_eq!(controller.status().preferred, Some(gpu.id));
    let next = controller
        .admit(PlacementWork::Inference, &[cpu, mixed])
        .unwrap();
    assert_eq!(
        (next.id, next.reason),
        (mixed.id, PreferenceReason::ForcedInfeasible)
    );
    assert_eq!(
        controller.report(&pin.ticket, PlacementEvent::ComputeCompleted),
        Err(PreferenceError::InvalidTicket)
    );
    controller
        .report(&next.ticket, PlacementEvent::ComputeCompleted)
        .unwrap();
    assert_eq!(
        controller.admit(PlacementWork::Optimizer, &[]).unwrap_err(),
        PreferenceError::NoFeasiblePlacement
    );
    assert_eq!(controller.status().preferred, None);
    assert_eq!(controller.status().challenger, None);
    assert_eq!(
        boundary(&mut controller, &[cpu]),
        (cpu.id, PreferenceReason::Initial)
    );
}

#[test]
fn ticket_identity_rejects_foreign_and_repeated_terminal_reports() {
    let mut a = PlacementPreference::new(policy(0, 1)).unwrap();
    let mut b = PlacementPreference::new(policy(0, 1)).unwrap();
    let choices = [candidate(7, 0)];
    let left = a.admit(PlacementWork::Inference, &choices).unwrap();
    let right = b.admit(PlacementWork::Optimizer, &choices).unwrap();
    let before = a.status();
    assert_eq!(
        a.report(&right.ticket, PlacementEvent::ComputeCompleted),
        Err(PreferenceError::InvalidTicket)
    );
    assert_eq!(a.status(), before);
    a.report(&left.ticket, PlacementEvent::ComputeAborted)
        .unwrap();
    assert_eq!(
        a.report(&left.ticket, PlacementEvent::ComputeAborted),
        Err(PreferenceError::InvalidTicket)
    );
    b.report(&right.ticket, PlacementEvent::ComputeCompleted)
        .unwrap();
    b.report(&right.ticket, PlacementEvent::OptimizerCommitted)
        .unwrap();
    assert_eq!(b.status().phase, PlacementPhase::Idle);
    let newer = b.admit(PlacementWork::Optimizer, &choices).unwrap();
    assert_eq!(
        b.report(&right.ticket, PlacementEvent::OptimizerAborted),
        Err(PreferenceError::InvalidTicket)
    );
    b.report(&newer.ticket, PlacementEvent::ComputeAborted)
        .unwrap();
    assert_eq!(b.status().phase, PlacementPhase::Idle);
}

#[test]
fn threshold_and_streak_are_inclusive_and_restart_on_a_changed_challenger() {
    let mut controller = PlacementPreference::new(policy(1_000, 3)).unwrap();
    let incumbent = candidate(3, 100);
    let exact = candidate(1, 90);
    let other = candidate(2, 80);
    assert_eq!(
        boundary(&mut controller, &[incumbent]),
        (incumbent.id, PreferenceReason::Initial)
    );

    for expected in [1, 2] {
        assert_eq!(
            boundary(&mut controller, &[exact, incumbent]),
            (incumbent.id, PreferenceReason::KeptStreak)
        );
        assert_eq!(
            controller.status().challenger.unwrap().consecutive_wins,
            expected
        );
    }
    let snapshot = controller.status();
    assert_eq!(
        controller
            .admit(PlacementWork::Inference, &[exact, exact])
            .unwrap_err(),
        PreferenceError::DuplicateCandidate { id: exact.id }
    );
    assert_eq!(controller.status(), snapshot);
    assert_eq!(
        boundary(&mut controller, &[other, incumbent]),
        (incumbent.id, PreferenceReason::KeptStreak)
    );
    let challenger = controller.status().challenger.unwrap();
    assert_eq!((challenger.id, challenger.consecutive_wins), (other.id, 1));
    assert_eq!(
        boundary(&mut controller, &[incumbent, candidate(1, 91)]),
        (incumbent.id, PreferenceReason::KeptMargin)
    );
    assert!(controller.status().challenger.is_none());
    for expected in [1, 2] {
        assert_eq!(
            boundary(&mut controller, &[incumbent, exact]),
            (incumbent.id, PreferenceReason::KeptStreak)
        );
        assert_eq!(
            controller.status().challenger.unwrap().consecutive_wins,
            expected
        );
    }
    assert_eq!(
        boundary(&mut controller, &[incumbent, exact]),
        (exact.id, PreferenceReason::PerformanceSwitch)
    );
    assert!(controller.status().challenger.is_none());
}

#[test]
fn tie_preference_and_extreme_costs_are_exact() {
    assert!(matches!(
        PlacementPreference::new(policy(10_001, 1)),
        Err(PreferenceError::InvalidPolicy)
    ));
    let mut controller = PlacementPreference::new(policy(0, 1)).unwrap();
    let first = candidate(8, 0);
    let smaller_id = candidate(1, 0);
    assert_eq!(
        boundary(&mut controller, &[first]),
        (first.id, PreferenceReason::Initial)
    );
    assert_eq!(
        boundary(&mut controller, &[smaller_id, first]),
        (first.id, PreferenceReason::KeptBest)
    );
    assert_eq!(
        boundary(&mut controller, &[first, smaller_id]),
        (first.id, PreferenceReason::KeptBest)
    );
    assert_eq!(
        controller.admit(PlacementWork::Inference, &[]).unwrap_err(),
        PreferenceError::NoFeasiblePlacement
    );
    assert_eq!(
        boundary(&mut controller, &[first, smaller_id]),
        (smaller_id.id, PreferenceReason::Initial)
    );

    let mut controller = PlacementPreference::new(policy(10_000, 1)).unwrap();
    let largest = candidate(8, u64::MAX);
    boundary(&mut controller, &[largest]);
    assert_eq!(
        boundary(&mut controller, &[largest, candidate(1, 1)]),
        (largest.id, PreferenceReason::KeptMargin)
    );
    assert_eq!(
        boundary(&mut controller, &[largest, smaller_id]),
        (smaller_id.id, PreferenceReason::PerformanceSwitch)
    );
}

#[test]
fn generated_boundaries_match_a_separate_savings_and_history_model() {
    let mut seed = 0xe714_123du32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 16
    };
    for (bps, needed) in [(0, 1), (1_000, 3), (10_000, 2), (5_375, 4)] {
        let mut controller = PlacementPreference::new(policy(bps, needed)).unwrap();
        let mut previous: Option<PlacementId> = None;
        let mut recent_wins = Vec::new();
        for index in 0..384 {
            let mut choices = Vec::new();
            for id in 0..4 {
                let value = next();
                if value % 3 != 0 {
                    choices.push(candidate(
                        id,
                        if value & 8 == 0 {
                            0
                        } else {
                            u64::from(value % 32)
                        },
                    ));
                }
            }
            choices.reverse();
            let best = choices
                .iter()
                .min_by_key(|c| (c.observed_ns, c.id))
                .copied();
            let Some(best) = best else {
                assert_eq!(
                    controller
                        .admit(PlacementWork::Inference, &choices)
                        .unwrap_err(),
                    PreferenceError::NoFeasiblePlacement
                );
                previous = None;
                recent_wins.clear();
                continue;
            };
            let prior = choices.iter().find(|c| Some(c.id) == previous);
            let (expected, reason) = match prior {
                None => {
                    recent_wins.clear();
                    (
                        best.id,
                        if previous.is_some() {
                            PreferenceReason::ForcedInfeasible
                        } else {
                            PreferenceReason::Initial
                        },
                    )
                }
                Some(prior) if prior.observed_ns == best.observed_ns => {
                    recent_wins.clear();
                    (prior.id, PreferenceReason::KeptBest)
                }
                Some(prior) => {
                    let fractional = u128::from(prior.observed_ns) * u128::from(bps);
                    let required_savings = fractional.div_ceil(10_000);
                    let savings = u128::from(prior.observed_ns - best.observed_ns);
                    if savings < required_savings {
                        recent_wins.clear();
                        (prior.id, PreferenceReason::KeptMargin)
                    } else {
                        recent_wins.push(best.id);
                        let consecutive = recent_wins
                            .iter()
                            .rev()
                            .take_while(|id| **id == best.id)
                            .count();
                        if consecutive == needed as usize {
                            recent_wins.clear();
                            (best.id, PreferenceReason::PerformanceSwitch)
                        } else {
                            (prior.id, PreferenceReason::KeptStreak)
                        }
                    }
                }
            };
            let work = if index % 2 == 0 {
                PlacementWork::Optimizer
            } else {
                PlacementWork::Inference
            };
            let actual = controller.admit(work, &choices).unwrap();
            assert_eq!((actual.id, actual.reason), (expected, reason));
            let before_busy = controller.status();
            assert_eq!(
                controller.admit(work, &[]).unwrap_err(),
                PreferenceError::Busy
            );
            assert_eq!(controller.status(), before_busy);
            controller
                .report(&actual.ticket, PlacementEvent::ComputeCompleted)
                .unwrap();
            if work == PlacementWork::Optimizer {
                assert_eq!(controller.status().pinned, Some(expected));
                controller
                    .report(&actual.ticket, PlacementEvent::OptimizerCommitted)
                    .unwrap();
            }
            assert_eq!(controller.status().phase, PlacementPhase::Idle);
            previous = Some(expected);
        }
    }
}

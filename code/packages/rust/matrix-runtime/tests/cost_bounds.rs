use matrix_runtime::cost_bounds::{
    compare_cost_bounds, CostBoundComparison, CostBoundError, CostInterval,
};

fn interval(lower_ns: u64, upper_ns: u64) -> CostInterval {
    CostInterval { lower_ns, upper_ns }
}

#[test]
fn uses_pessimistic_challenger_and_optimistic_incumbent_with_one_switch() {
    use CostBoundComparison::{ConfirmedImprovement, InsufficientMargin, NoStrictImprovement};
    let incumbent = interval(100, 200);
    let challenger = interval(10, 89);
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 1, 1000),
        Ok(ConfirmedImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 1, 1001),
        Ok(InsufficientMargin)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 2, 1000),
        Ok(InsufficientMargin)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 11, 0),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, interval(10, 101), 0, 0),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, interval(151, 180), 0, 0),
        Ok(NoStrictImprovement)
    );

    // Charging movement twice would fail this otherwise exact margin.
    let two_step_horizon = interval(160, 200);
    let challenger_horizon = interval(100, 130);
    assert_eq!(
        compare_cost_bounds(two_step_horizon, challenger_horizon, 10, 1250),
        Ok(ConfirmedImprovement),
    );
}

#[test]
fn admits_zero_and_maximum_duration_without_wrap_or_rounded_thresholds() {
    use CostBoundComparison::{ConfirmedImprovement, InsufficientMargin, NoStrictImprovement};
    let zero = interval(0, 0);
    let one = interval(1, 1);
    assert_eq!(
        compare_cost_bounds(zero, zero, 0, 0),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(interval(0, 900), zero, 0, 1),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(one, zero, 0, 10_000),
        Ok(ConfirmedImprovement)
    );
    assert_eq!(
        compare_cost_bounds(one, zero, 1, 0),
        Ok(NoStrictImprovement)
    );

    let max = u64::MAX;
    let incumbent = interval(max, max);
    assert_eq!(
        compare_cost_bounds(incumbent, incumbent, max, 0),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, zero, max, 0),
        Ok(NoStrictImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, one, 0, 10_000),
        Ok(InsufficientMargin)
    );

    // The mathematical 20% boundary is exactly integral at this width.
    let upper_at_margin = max / 5 * 4;
    let challenger = interval(1, upper_at_margin - 1);
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 1, 2_000),
        Ok(ConfirmedImprovement)
    );
    assert_eq!(
        compare_cost_bounds(incumbent, challenger, 2, 2_000),
        Ok(InsufficientMargin)
    );
}

#[test]
fn validates_both_intervals_then_margin_before_comparing() {
    use CostBoundError::{InvertedChallenger, InvertedIncumbent, MarginOutOfRange};
    let inverted = interval(1, 0);
    let zero = interval(0, 0);
    assert_eq!(
        compare_cost_bounds(inverted, inverted, u64::MAX, u16::MAX),
        Err(InvertedIncumbent)
    );
    assert_eq!(
        compare_cost_bounds(zero, inverted, u64::MAX, u16::MAX),
        Err(InvertedChallenger)
    );
    assert_eq!(
        compare_cost_bounds(zero, zero, u64::MAX, 10_001),
        Err(MarginOutOfRange)
    );
    assert_eq!(
        compare_cost_bounds(zero, zero, u64::MAX, u16::MAX),
        Err(MarginOutOfRange)
    );
}

/// Enumerate every cost pair for tiny intervals. The reference compares
/// adjusted actual costs directly and uses the fraction the challenger may
/// retain, without taking a worst-case endpoint or subtracting the challenger.
fn compare_every_pair(
    incumbent: CostInterval,
    challenger: CostInterval,
    movement_ns: u64,
    minimum_improvement_basis_points: u16,
) -> CostBoundComparison {
    let retained = 10_000 - u128::from(minimum_improvement_basis_points);
    let mut strict = true;
    let mut margin = true;
    for old in incumbent.lower_ns..=incumbent.upper_ns {
        for trial in challenger.lower_ns..=challenger.upper_ns {
            let adjusted = u128::from(trial) + u128::from(movement_ns);
            strict &= adjusted < u128::from(old);
            margin &= adjusted * 10_000 <= u128::from(old) * retained;
        }
    }
    match (strict, margin) {
        (false, _) => CostBoundComparison::NoStrictImprovement,
        (true, false) => CostBoundComparison::InsufficientMargin,
        (true, true) => CostBoundComparison::ConfirmedImprovement,
    }
}

#[test]
fn all_tiny_cost_rectangles_match_every_pair_oracle() {
    let intervals: Vec<_> = (0..=7)
        .flat_map(|lower| (lower..=7).map(move |upper| interval(lower, upper)))
        .collect();
    for &incumbent in &intervals {
        for &challenger in &intervals {
            for movement_ns in 0..=5 {
                for basis_points in [0, 1, 1000, 2500, 3333, 5000, 9999, 10_000] {
                    assert_eq!(
                        compare_cost_bounds(incumbent, challenger, movement_ns, basis_points),
                        Ok(compare_every_pair(
                            incumbent,
                            challenger,
                            movement_ns,
                            basis_points
                        )),
                    );
                }
            }
        }
    }
}

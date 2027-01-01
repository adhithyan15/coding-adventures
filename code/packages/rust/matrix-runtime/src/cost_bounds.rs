//! Compare closed placement cost intervals including one switch cost.

const BASIS_POINTS: u128 = 10_000;

/// Inclusive cost endpoints for one workload and evaluation horizon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostInterval {
    /// Optimistic cost in nanoseconds.
    pub lower_ns: u64,
    /// Pessimistic cost in nanoseconds.
    pub upper_ns: u64,
}

/// What the caller's endpoints establish about the proposed switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostBoundComparison {
    /// A strict saving meets the requested inclusive margin.
    ConfirmedImprovement,
    /// The endpoints cannot establish a strict saving.
    NoStrictImprovement,
    /// A strict saving falls below the requested margin.
    InsufficientMargin,
}

/// A malformed interval or margin in the comparison request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostBoundError {
    /// The incumbent's lower endpoint exceeds its upper endpoint.
    InvertedIncumbent,
    /// The challenger's lower endpoint exceeds its upper endpoint.
    InvertedChallenger,
    /// The minimum improvement exceeds 10,000 basis points.
    MarginOutOfRange,
}

/// Compare the challenger's pessimistic cost plus one movement cost with the
/// incumbent's optimistic cost over the same workload and horizon.
///
/// Validate the incumbent interval, the challenger interval and the margin in
/// that order. A switch must be strictly cheaper even for a zero margin. Its
/// saving relative to the incumbent lower endpoint must reach the margin
/// exactly or exceed it. Confirmation is conditional on the supplied bounds.
///
/// The result only describes the comparison. The caller owns the decision
/// to change placement.
pub fn compare_cost_bounds(
    incumbent: CostInterval,
    challenger: CostInterval,
    movement_ns: u64,
    minimum_improvement_basis_points: u16,
) -> Result<CostBoundComparison, CostBoundError> {
    if incumbent.lower_ns > incumbent.upper_ns {
        return Err(CostBoundError::InvertedIncumbent);
    }
    if challenger.lower_ns > challenger.upper_ns {
        return Err(CostBoundError::InvertedChallenger);
    }
    let margin = u128::from(minimum_improvement_basis_points);
    if margin > BASIS_POINTS {
        return Err(CostBoundError::MarginOutOfRange);
    }

    let incumbent_floor = u128::from(incumbent.lower_ns);
    let switched_ceiling = u128::from(challenger.upper_ns) + u128::from(movement_ns);
    if switched_ceiling >= incumbent_floor {
        return Ok(CostBoundComparison::NoStrictImprovement);
    }

    // Strict improvement makes the subtraction positive. Compare scaled
    // integers so a fractional basis point is never rounded into a tie.
    let saving = incumbent_floor - switched_ceiling;
    if saving * BASIS_POINTS < incumbent_floor * margin {
        return Ok(CostBoundComparison::InsufficientMargin);
    }
    Ok(CostBoundComparison::ConfirmedImprovement)
}

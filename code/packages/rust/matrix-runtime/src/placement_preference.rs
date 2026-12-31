//! Quiescent preference among caller-supplied feasible placements.
//!
//! Selection pins a candidate until the caller reports terminal disposition.
//! The controller does not perform or settle the work represented by that pin.

use std::{collections::BTreeMap, num::NonZeroU32, sync::Arc};

const BASIS_POINTS: u16 = 10_000;

/// Stable caller-owned identity of one placement for this workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacementId(pub u64);

/// An available candidate with a caller-observed comparable cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeasiblePlacement {
    pub id: PlacementId,
    pub observed_ns: u64,
}

/// Performance improvement needed while the incumbent remains feasible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferencePolicy {
    pub minimum_improvement_basis_points: u16,
    pub consecutive_wins: NonZeroU32,
}

/// The work whose placement will stay pinned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementWork {
    Inference,
    Optimizer,
}

/// A definitive event the caller has observed for its pinned work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementEvent {
    ComputeCompleted,
    ComputeAborted,
    OptimizerCommitted,
    OptimizerAborted,
}

/// The current phase of the single flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementPhase {
    Idle,
    Computing,
    AwaitingOptimizer,
}

/// The reason a candidate was selected at an admission boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceReason {
    Initial,
    ForcedInfeasible,
    KeptBest,
    KeptMargin,
    KeptStreak,
    PerformanceSwitch,
}

/// Immutable snapshot of a streak in progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementChallenge {
    pub id: PlacementId,
    pub consecutive_wins: u32,
}

/// Current preference and pin, for inspection by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferenceStatus {
    pub preferred: Option<PlacementId>,
    pub pinned: Option<PlacementId>,
    pub phase: PlacementPhase,
    pub challenger: Option<PlacementChallenge>,
}

/// An opaque identity for a pin in its originating controller.
#[derive(Clone, Debug)]
pub struct PlacementTicket {
    owner: Arc<()>,
    generation: u64,
}

/// The result of issuing a new placement pin.
#[derive(Debug)]
pub struct PlacementPin {
    pub id: PlacementId,
    pub ticket: PlacementTicket,
    pub reason: PreferenceReason,
}

/// Failure to configure, choose, or report on a placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceError {
    InvalidPolicy,
    Busy,
    NoFeasiblePlacement,
    DuplicateCandidate {
        id: PlacementId,
    },
    GenerationExhausted,
    InvalidTicket,
    InvalidEvent {
        phase: PlacementPhase,
        event: PlacementEvent,
    },
}

#[derive(Clone, Copy)]
enum FlightStage {
    Computing(PlacementWork),
    AwaitingOptimizer,
}

impl FlightStage {
    fn phase(self) -> PlacementPhase {
        match self {
            Self::Computing(_) => PlacementPhase::Computing,
            Self::AwaitingOptimizer => PlacementPhase::AwaitingOptimizer,
        }
    }
}

#[derive(Clone, Copy)]
struct Flight {
    id: PlacementId,
    generation: u64,
    stage: FlightStage,
}

/// A single-flight advisory controller for one caller-defined workload.
pub struct PlacementPreference {
    policy: PreferencePolicy,
    preferred: Option<PlacementId>,
    challenger: Option<PlacementChallenge>,
    flight: Option<Flight>,
    owner: Arc<()>,
    generation: u64,
}

impl PlacementPreference {
    /// Start idle, with neither a preferred placement nor a challenger.
    pub fn new(policy: PreferencePolicy) -> Result<Self, PreferenceError> {
        if policy.minimum_improvement_basis_points > BASIS_POINTS {
            return Err(PreferenceError::InvalidPolicy);
        }
        Ok(Self {
            policy,
            preferred: None,
            challenger: None,
            flight: None,
            owner: Arc::new(()),
            generation: 0,
        })
    }

    /// Inspect the current preference, pin and performance streak.
    pub fn status(&self) -> PreferenceStatus {
        PreferenceStatus {
            preferred: self.preferred,
            pinned: self.flight.map(|flight| flight.id),
            phase: self
                .flight
                .map_or(PlacementPhase::Idle, |flight| flight.stage.phase()),
            challenger: self.challenger,
        }
    }

    /// Prefer a feasible placement and pin it for the caller's next attempt.
    ///
    /// The complete feasible set applies only at this boundary. A live pin
    /// takes precedence over any new snapshot. An empty idle snapshot clears
    /// the preference and refuses admission.
    pub fn admit(
        &mut self,
        work: PlacementWork,
        feasible: &[FeasiblePlacement],
    ) -> Result<PlacementPin, PreferenceError> {
        if self.flight.is_some() {
            return Err(PreferenceError::Busy);
        }
        let mut costs = BTreeMap::new();
        for &FeasiblePlacement { id, observed_ns } in feasible {
            if costs.insert(id, observed_ns).is_some() {
                return Err(PreferenceError::DuplicateCandidate { id });
            }
        }
        let Some((&best_id, &best_cost)) = costs.iter().min_by_key(|(id, cost)| (**cost, **id))
        else {
            self.preferred = None;
            self.challenger = None;
            return Err(PreferenceError::NoFeasiblePlacement);
        };
        let generation = self
            .generation
            .checked_add(1)
            .ok_or(PreferenceError::GenerationExhausted)?;
        let (id, reason, challenger) = self.choose(&costs, best_id, best_cost);

        self.preferred = Some(id);
        self.challenger = challenger;
        self.generation = generation;
        self.flight = Some(Flight {
            id,
            generation,
            stage: FlightStage::Computing(work),
        });
        Ok(PlacementPin {
            id,
            ticket: PlacementTicket {
                owner: Arc::clone(&self.owner),
                generation,
            },
            reason,
        })
    }

    fn choose(
        &self,
        costs: &BTreeMap<PlacementId, u64>,
        best: PlacementId,
        best_cost: u64,
    ) -> (PlacementId, PreferenceReason, Option<PlacementChallenge>) {
        let Some(incumbent) = self.preferred else {
            return (best, PreferenceReason::Initial, None);
        };
        let Some(&incumbent_cost) = costs.get(&incumbent) else {
            return (best, PreferenceReason::ForcedInfeasible, None);
        };
        if best_cost == incumbent_cost {
            return (incumbent, PreferenceReason::KeptBest, None);
        }
        let retained_basis_points = BASIS_POINTS - self.policy.minimum_improvement_basis_points;
        if u128::from(best_cost) * u128::from(BASIS_POINTS)
            > u128::from(incumbent_cost) * u128::from(retained_basis_points)
        {
            return (incumbent, PreferenceReason::KeptMargin, None);
        }

        // A stored count is always below the policy's required count.
        let count = self
            .challenger
            .filter(|challenge| challenge.id == best)
            .map_or(1, |challenge| challenge.consecutive_wins + 1);
        if count == self.policy.consecutive_wins.get() {
            (best, PreferenceReason::PerformanceSwitch, None)
        } else {
            (
                incumbent,
                PreferenceReason::KeptStreak,
                Some(PlacementChallenge {
                    id: best,
                    consecutive_wins: count,
                }),
            )
        }
    }

    /// Report a definitive event for the current ticket.
    ///
    /// Successful optimizer compute leaves the pin live until a definitive
    /// optimizer disposition. An unresolved outcome calls for no report.
    pub fn report(
        &mut self,
        ticket: &PlacementTicket,
        event: PlacementEvent,
    ) -> Result<(), PreferenceError> {
        let flight = self.flight.ok_or(PreferenceError::InvalidTicket)?;
        if !Arc::ptr_eq(&ticket.owner, &self.owner) || ticket.generation != flight.generation {
            return Err(PreferenceError::InvalidTicket);
        }
        self.flight = match (flight.stage, event) {
            (
                FlightStage::Computing(PlacementWork::Optimizer),
                PlacementEvent::ComputeCompleted,
            ) => Some(Flight {
                stage: FlightStage::AwaitingOptimizer,
                ..flight
            }),
            (
                FlightStage::Computing(_),
                PlacementEvent::ComputeCompleted | PlacementEvent::ComputeAborted,
            )
            | (
                FlightStage::AwaitingOptimizer,
                PlacementEvent::OptimizerCommitted | PlacementEvent::OptimizerAborted,
            ) => None,
            _ => {
                return Err(PreferenceError::InvalidEvent {
                    phase: flight.stage.phase(),
                    event,
                })
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_maximum_is_issued_once_then_refuses_without_state_change() {
        let mut controller = PlacementPreference::new(PreferencePolicy {
            minimum_improvement_basis_points: 0,
            consecutive_wins: NonZeroU32::new(1).unwrap(),
        })
        .unwrap();
        controller.generation = u64::MAX - 1;
        let feasible = [FeasiblePlacement {
            id: PlacementId(1),
            observed_ns: 10,
        }];
        let last = controller
            .admit(PlacementWork::Inference, &feasible)
            .unwrap();
        assert_eq!(last.ticket.generation, u64::MAX);
        controller
            .report(&last.ticket, PlacementEvent::ComputeCompleted)
            .unwrap();
        let status = controller.status();
        assert_eq!(
            controller
                .admit(PlacementWork::Inference, &feasible)
                .unwrap_err(),
            PreferenceError::GenerationExhausted
        );
        assert_eq!(controller.status(), status);
        assert_eq!(
            controller.report(&last.ticket, PlacementEvent::ComputeCompleted),
            Err(PreferenceError::InvalidTicket)
        );
    }
}

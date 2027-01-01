//! Model one stage's service from explicit demand and calibrated rates.

use core::num::NonZeroU64;

/// The work and logical traffic attributed to one stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageWork {
    /// Operations measured using the same convention as the compute rate.
    pub operations: u64,
    /// Logical traffic bytes measured at the memory rate's accounting boundary.
    pub memory_bytes: u64,
}

/// Calibrated service rates for this stage under the expected load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageRates {
    /// Sustained operations per second, when supplied for this workload.
    pub compute_ops_per_second: Option<NonZeroU64>,
    /// Usable memory bytes per second, when supplied for this traffic.
    pub memory_bytes_per_second: Option<NonZeroU64>,
}

/// Estimated nanosecond durations with full overlap of compute and memory work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageService {
    /// Rounded compute service duration.
    pub compute_ns: u64,
    /// Rounded memory service duration.
    pub memory_ns: u64,
    /// Maximum of the compute and memory service durations.
    pub overlapped_ns: u64,
    /// Fixed external launch duration supplied by the caller.
    pub launch_ns: u64,
    /// Overlapped service plus the external launch duration.
    pub total_ns: u64,
}

/// The resource for which service was requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageResource {
    /// Compute operations.
    Compute,
    /// Logical memory traffic.
    Memory,
}

/// A stage's input rates or resulting nanoseconds could not describe its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageServiceError {
    /// This resource has positive demand and no rate.
    MissingRate(StageResource),
    /// This resource's rounded service duration exceeds `u64::MAX`.
    DurationOverflow(StageResource),
    /// Adding external launch duration exceeds `u64::MAX`.
    TotalOverflow,
}

/// Estimate service for one stage under the given rates and overlap assumption.
///
/// Compute and memory durations each round up to nanoseconds. Zero demand
/// needs no rate. A fixed launch duration is charged once, even if demand
/// is zero. Errors are returned in compute, memory, then total order.
/// Rates depend on the workload, so the result is a modeled duration.
pub fn estimate_stage_service(
    work: StageWork,
    rates: StageRates,
    launch_ns: u64,
) -> Result<StageService, StageServiceError> {
    let compute_ns = service_ns(
        work.operations,
        rates.compute_ops_per_second,
        StageResource::Compute,
    )?;
    let memory_ns = service_ns(
        work.memory_bytes,
        rates.memory_bytes_per_second,
        StageResource::Memory,
    )?;
    let overlapped_ns = compute_ns.max(memory_ns);
    let total_ns = overlapped_ns
        .checked_add(launch_ns)
        .ok_or(StageServiceError::TotalOverflow)?;
    Ok(StageService {
        compute_ns,
        memory_ns,
        overlapped_ns,
        launch_ns,
        total_ns,
    })
}

fn service_ns(
    amount: u64,
    rate: Option<NonZeroU64>,
    resource: StageResource,
) -> Result<u64, StageServiceError> {
    if amount == 0 {
        return Ok(0);
    }
    let rate = rate.ok_or(StageServiceError::MissingRate(resource))?;
    // The scaled numerator is below 2^94 for every u64 demand. Round in
    // the wide type first so even a fractional excess over u64::MAX fails.
    let numerator = u128::from(amount) * 1_000_000_000;
    let duration = numerator.div_ceil(u128::from(rate.get()));
    u64::try_from(duration).map_err(|_| StageServiceError::DurationOverflow(resource))
}

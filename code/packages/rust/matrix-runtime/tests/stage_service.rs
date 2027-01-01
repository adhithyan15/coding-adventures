use matrix_runtime::stage_service::{
    estimate_stage_service, StageRates, StageResource, StageService, StageServiceError, StageWork,
};
use std::num::NonZeroU64;

const NS_PER_SECOND: u64 = 1_000_000_000;

fn score(
    operations: u64,
    memory_bytes: u64,
    compute_rate: u64,
    memory_rate: u64,
    launch_ns: u64,
) -> Result<StageService, StageServiceError> {
    estimate_stage_service(
        StageWork {
            operations,
            memory_bytes,
        },
        StageRates {
            compute_ops_per_second: NonZeroU64::new(compute_rate),
            memory_bytes_per_second: NonZeroU64::new(memory_rate),
        },
        launch_ns,
    )
}

#[test]
fn rounds_up_each_resource_and_adds_external_launch_once() {
    let expected = StageService {
        compute_ns: 3,
        memory_ns: 2,
        overlapped_ns: 3,
        launch_ns: 17,
        total_ns: 20,
    };
    assert_eq!(score(5, 8, 2_000_000_000, 4_000_000_000, 17), Ok(expected));
    assert_eq!(
        score(8, 5, 4_000_000_000, 2_000_000_000, 17),
        Ok(StageService {
            memory_ns: 3,
            compute_ns: 2,
            ..expected
        }),
    );
    assert_eq!(
        score(1, 1, u64::MAX, u64::MAX, 17),
        Ok(StageService {
            compute_ns: 1,
            memory_ns: 1,
            overlapped_ns: 1,
            launch_ns: 17,
            total_ns: 18,
        }),
    );
    assert_eq!(score(0, 7, 0, 3, 0).unwrap().memory_ns, 2_333_333_334);
    assert_eq!(
        score(0, 0, 0, 0, u64::MAX).unwrap(),
        StageService {
            compute_ns: 0,
            memory_ns: 0,
            overlapped_ns: 0,
            launch_ns: u64::MAX,
            total_ns: u64::MAX,
        }
    );
}

#[test]
fn missing_rates_and_overflow_have_deterministic_resource_order() {
    use StageResource::{Compute, Memory};
    use StageServiceError::{DurationOverflow, MissingRate, TotalOverflow};
    assert_eq!(score(1, 1, 0, 0, 0), Err(MissingRate(Compute)));
    assert_eq!(
        score(1, u64::MAX, 0, 1, u64::MAX),
        Err(MissingRate(Compute))
    );
    assert_eq!(score(u64::MAX, 1, 1, 0, 0), Err(DurationOverflow(Compute)));
    assert_eq!(score(1, 1, 1, 0, u64::MAX), Err(MissingRate(Memory)));
    assert_eq!(
        score(0, u64::MAX, 0, 1, u64::MAX),
        Err(DurationOverflow(Memory))
    );
    assert_eq!(score(u64::MAX, 0, NS_PER_SECOND, 0, 1), Err(TotalOverflow));
}

#[test]
fn exact_u64_endpoints_include_a_fractional_duration_above_maximum() {
    let max = u64::MAX;
    let accepted = score(max - 7, max, NS_PER_SECOND, NS_PER_SECOND, 0).unwrap();
    assert_eq!(
        (accepted.compute_ns, accepted.memory_ns, accepted.total_ns),
        (max - 7, max, max)
    );
    assert_eq!(
        score(max - 7, 0, NS_PER_SECOND, 0, 7).unwrap().total_ns,
        max
    );
    assert_eq!(
        score(max - 7, 0, NS_PER_SECOND, 0, 8),
        Err(StageServiceError::TotalOverflow)
    );
    // The floor is u64::MAX, with remainder 709,551,615. The ceiling is
    // one past the representable limit and must fail rather than wrap.
    assert_eq!(
        score(18_446_744_055_262_807_542, 0, 999_999_999, 0, 0),
        Err(StageServiceError::DurationOverflow(StageResource::Compute)),
    );
    assert!(score(18_446_744_055_262_807_541, 0, 999_999_999, 0, 0).is_ok());
}

/// Search for the first integer duration whose accumulated service covers
/// demand. The oracle never divides the scaled demand by the rate.
fn reference_duration(
    amount: u64,
    rate: u64,
    resource: StageResource,
) -> Result<u64, StageServiceError> {
    if amount == 0 {
        return Ok(0);
    }
    if rate == 0 {
        return Err(StageServiceError::MissingRate(resource));
    }
    let enough = |time| {
        u128::from(time) * u128::from(rate) >= u128::from(amount) * u128::from(NS_PER_SECOND)
    };
    let mut first = 0;
    let mut last = u64::MAX;
    if !enough(last) {
        return Err(StageServiceError::DurationOverflow(resource));
    }
    while first < last {
        let mid = first + (last - first) / 2;
        if enough(mid) {
            last = mid;
        } else {
            first = mid + 1;
        }
    }
    Ok(first)
}

fn reference(
    operations: u64,
    memory_bytes: u64,
    compute_rate: u64,
    memory_rate: u64,
    launch_ns: u64,
) -> Result<StageService, StageServiceError> {
    let compute_ns = reference_duration(operations, compute_rate, StageResource::Compute)?;
    let memory_ns = reference_duration(memory_bytes, memory_rate, StageResource::Memory)?;
    let body = compute_ns.max(memory_ns);
    let total = u64::try_from(u128::from(body) + u128::from(launch_ns))
        .map_err(|_| StageServiceError::TotalOverflow)?;
    Ok(StageService {
        compute_ns,
        memory_ns,
        overlapped_ns: body,
        launch_ns,
        total_ns: total,
    })
}

#[test]
fn generated_boundary_products_match_independent_integer_search() {
    let amounts = [0, 1, 2, 1024, 18_446_744_055_262_807_542, u64::MAX];
    let rates = [
        0,
        1,
        3,
        NS_PER_SECOND - 1,
        NS_PER_SECOND,
        NS_PER_SECOND + 1,
        u64::MAX,
    ];
    for operations in amounts {
        for bytes in amounts {
            for compute in rates {
                for memory in rates {
                    for launch in [0, 1, 13, u64::MAX] {
                        assert_eq!(
                            score(operations, bytes, compute, memory, launch),
                            reference(operations, bytes, compute, memory, launch),
                        );
                    }
                }
            }
        }
    }
}

# MX04 — Calibrated single-stage service estimate

A caller can estimate the service time of one stage from explicit work counts
and sustained rates. The operation count and compute rate must use the same
counting convention. Logical traffic bytes and usable memory bandwidth must
refer to the same accounting boundary and workload conditions. Calibration
depends on the operation mix, traffic pattern and load.

## Time model

For each resource with positive demand, divide the demand by its supplied
rate and round up to an integer number of nanoseconds:

```text`
compute_ns    = ceil(operations * 1,000,000,000 / compute_operations_per_second)
memory_ns     = ceil(memory_bytes * 1,000,000,000 / memory_bytes_per_second)
overlapped_ns = max(compute_ns, memory_ns)
total_ns      = overlapped_ns + launch_ns
```

The maximum models full overlap between compute and memory service. Comparing
the two reported durations identifies the larger rounded term or a rounded
tie. An explicitly supplied fixed launch cost is outside both service terms
and added once. Supply zero when no separate launch cost applies. For an
empty stage, both service times are zero and the total is the supplied launch
cost.

These durations are modeled scores under the stated overlap and calibration
assumptions. Use measured rates that exclude any fixed costs supplied
separately. The model supplies no physical guarantee and owns no graph
counting, calibration, placement or execution.

## Rust API

Use `matrix_runtime::stage_service::estimate_stage_service(work, rates, launch_ns)`.
`StageWork` has two `u64` fields, `operations` and `memory_bytes`. `StageRates`
has two `Option<NonZeroU64>` fields, `compute_ops_per_second` and
`memory_bytes_per_second`. All five reported durations use `u64` nanoseconds.

Zero demand produces zero service whether or not that resource has a
supplied rate. Positive demand with no supplied rate returns
`StageServiceError::MissingRate(StageResource)`. A rounded service duration
above `u64::MAX` returns `DurationOverflow(StageResource)`. Overflow adding
the launch cost returns `TotalOverflow`. The routine checks compute service
first, then memory service, then the total. Arithmetic widens before
multiplying and never wraps or saturates.

The function accepts only data, uses no host services, and leaves the existing
planner cost model and `BackendProfile` contract in place.

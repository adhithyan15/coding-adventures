## [Unreleased] — Score placed buffer footprints and dependency paths

Add structured diagnostics for a ComputeIR plan. Report explicit buffer
peaks, per-route payload movement, the sum of annotated durations, and the
critical path through produced or copied values. Preserve the distinction
between an estimate of zero and an operation without timing.

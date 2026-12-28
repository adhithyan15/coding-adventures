# Sensor-gap CPU measurement boundary

The first local slice adds a deterministic paired whole-gap collector and
recognizes `sensor-gap-bench measure uci374 --member FILE`. Measurement needs
an explicit worker runner. When none is bound, the command returns an
unavailable error before opening the selected file. With an injected runner
it reuses the existing selected-member read cap and complete-report bound.
The ordinary synthetic and UCI command reports stay unchanged.

The paired collector takes two lane callables, each with its own expected
finite numeric vector for the same fixed workload, and a monotonic
nanosecond clock. Each callable returns the ordered vector for one whole gap.
Check exact output equality against that lane's frozen expectation before
reporting one work unit. Equivalent work counts do not require equivalent
predictions. The timed callback includes lane validation as well as the
selected workload. Reuse the shared collector with 40 measured pairs, order
seed 23807, one gap per batch and calibration target 1 ns. Summarize each
lane using the shared median and sorted rank 38 of 40. Clock regression,
zero duration and output drift produce no measurements.

## Linux worker startup

`sensor-gap-bench measure startup` launches one fresh worker of the fixed
module `sensor_gap_bench.worker` with the running Python interpreter in
isolated mode. It takes no member, executable, environment or worker
arguments. The child imports the comparison and native backend, writes its
ready record, and exits. No fits or predictions run in this probe.

The ready wire record is exactly 12 bytes. ASCII `RDY1` precedes an unsigned
64-bit big-endian worker peak RSS in Linux KiB, measured with
`getrusage(RUSAGE_SELF).ru_maxrss` after imports. Accept one record only,
with EOF and successful worker exit. Read at most one sentinel byte beyond
the record; extra, truncated and invalid messages fail closed. The parent
measures elapsed nanoseconds from immediately before launch to receipt of the
complete record using a nonnegative monotonic clock.

The parent checks a 900-second deadline and samples only the direct child's
Linux `/proc` resident size while waiting, with a 50 ms cap on each read wait. A poll count derived from the
deadline and wire extent guards against a stuck clock. The proposed 1 GiB RSS ceiling is checked against each live
sample and the final peak record using 1024 bytes per KiB. Exact
kernel memory confinement is outside this scope. The parent closes the input pipe immediately and combines worker stderr
with the same bounded output pipe. Diagnostics therefore fail the wire
contract and never reach the caller. The parent closes its stdout handle
and kills and reaps the direct child on error.

Report startup duration, worker peak bytes, and observed Linux runtime/arch
identity with explicit measurement provenance. Report fitting, inference,
and warm comparisons as unavailable. Unsupported hosts fail before launch.
The ordinary comparison commands and digests stay unchanged.

## Open workload qualification

Real UCI worker execution, separate fit and inference stage events, distinct
size accounting, and paired warm lanes on a fixed masked validation gap
remain open. The startup probe measures only process launch/import and the
worker's reported peak through its ready signal.

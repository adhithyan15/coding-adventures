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

## Pinned validation-gap workload

On Linux, the installed `measure uci374 --member FILE` command binds a
second mode of the same fixed worker. The caller opens one regular file and
reads bounded bytes. The parent waits for the complete ready record before
sending that member through the child's input pipe, then closes the pipe.
Both directions observe the direct-child deadline and sampled RSS ceiling.
The worker receives no pathname, inherited environment, or caller-defined
launch arguments. It provides one bounded canonical JSON measurement after
ready. Reject missing, malformed, oversized or extra response data and
failed worker exit before writing any success report.

The workload uses the pinned canonical member and the previously
validation-locked neighbor-change and real tanh4 specimens. The learned
specimen fits once with seed 7 on the fixed real training profile, then
restores its final checkpoint. Measure fit separately from preparation and
restore. Observe the first prediction on each prepared slice separately
from warm measurements. Use the fixed 36-step validation mask starting at
step 5328 for both lanes. No test targets participate in fitting, locking,
or measurement.

Warm probes compare preprocessing, prediction on already prepared inputs,
and end-to-end on the same masked gap. Keep one gap per work unit, forty
paired observations, order seed 23807, batch size one, and a one-nanosecond
calibration target. Each lane must return and verify its own ordered
numeric output before counting a sample. Record median and rank 38 of 40,
with each phase's inclusions and exclusions. Record logical preprocessing,
scaler, model weights and checkpoint payload sizes independently of the
direct-child RSS. Include startup/import time, fit time, first predictions,
local host/build observations and scope. Report unknown provenance
explicitly. Preserve ordinary comparison command bytes.

## Portable process protocol qualification

The installed measurement entrypoints still require the actual Linux host.
They bind native readiness and resource sampling only after that check.
Within the fixed-child adapter, bind pipe readiness and bounded direct-child
status reads explicitly. The orchestration consumes only those bindings and
the child's two unbuffered streams. It retains the fixed argv, empty
environment, operation limits, and direct-child reap on every exit path.

The worker exchange uses an explicit peak sampler and a deferred optional
workload. It emits and flushes ready before invoking the workload, emits one
bounded result after analysis, and fails on any short write. The actual
worker supplies Linux resource sampling after importing the native backend.
Keep output and reported provenance byte-compatible.

Portable tests use owned streams and callbacks to verify timeout, backpressure,
closure, reaping, ready ordering, and terminal errors. Retain Linux-native
integration tests, and verify the installed measurement refusal on other
hosts separately. Both package fronts keep the existing branch-coverage
threshold. Scripted tests establish protocol behavior without measuring
another host's memory or timing.

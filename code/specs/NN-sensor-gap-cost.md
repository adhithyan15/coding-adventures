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

Installed process launch, bounded worker IPC, separate cold stage events,
RSS and observed target/build provenance remain open. No Linux measurements
or hardware claims result from the local coordinator and scripted clock.
The completed measurement path will bind an installed worker explicitly
and report both available and unavailable warm lanes without changing the
comparison digest.

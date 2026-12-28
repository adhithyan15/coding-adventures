# Sensor-gap comparison command

`sensor-gap-bench` runs the repository's fixed native CPU comparisons and
writes machine-readable JSON. It requires Python 3.12 and the matching
repository Python wheels.

```sh
sensor-gap-bench synthetic
sensor-gap-bench uci374 --member energydata_complete.csv
sensor-gap-bench artifact replay --file artifact.json --sha256 DIGEST
```

The synthetic mode uses the five-series panel from the CPU specification. UCI
mode accepts the original 11,979,363-byte CSV member from UCI Appliances
Energy Prediction (dataset 374). Supply the CSV itself. The command checks the
member against the digest pinned by the task loader.

The report includes validation locks, signed candidate-minus-simple error
differences where applicable, tails, and checkpoint identities and sizes.
It retains failed attempts and represents an unavailable stronger candidate
with a null lock. Checkpoint contents, model parameters, raw rows and local
paths stay out of stdout. The entire report is capped at 256 KiB including
its terminating newline. Invalid calls return a nonzero status and a fixed
diagnostic.

Artifact replay accepts one explicitly selected regular file and its expected
lowercase 64-character SHA-256. The host reads at most 32 KiB plus one
sentinel byte, then passes the bytes and expected digest to the comparison
library's bounded validator and replay API. On success it writes a canonical
JSON report with the three ordered row keys, residual predictions, and
reconstructed T4 temperatures. The path, digest, checkpoint bytes, parameters,
and provenance are not written. This command does not attest source or wheel
authorization.

Application code can bind an already assembled in-memory
`ArtifactExportState` with `sensor_gap_bench.artifact_export.export_to_sink`.
It must supply an authorizer for that state's exact metadata and owned
development example, and a sink for the resulting canonical bytes and digest.
The binding has no default authorization or storage, and benchmark-only
results produce no output. It does not wire the UCI command or claim a
production provenance authorization.

`bind_build_authorizer` can wrap the required permission callback with
independently supplied lowercase source and wheel SHA-256 pins. It compares
those pins with the exact metadata claims before consulting permission. This
wrapper does not derive or attest the pins; callers remain responsible for
their trust and for the permission policy.

The UCI comparison covers one building with artificial masks and is
exploratory. Host timing and memory are unmeasured. See the [command
specification](../../../specs/NN-sensor-gap-bench.md) for boundary details.

On Linux, `sensor-gap-bench measure startup` launches a fixed installed
worker, measures launch through its ready record, and reports the direct
worker's peak RSS through ready. Use
`sensor-gap-bench measure uci374 --member energydata_complete.csv` for the
fixed 36-step validation gap. It uses the locked neighbor-change baseline
and fits real-arm tanh4 at seed 7 once. The report separates preparation,
fit and restore, first predictions, and 40 paired warm runs each for
preprocessing, prediction, and end-to-end work. It records median and
rank 38 of 40, distinct payload sizes, and the observed direct-child RSS.
Elapsed measurements describe the current Linux host and installed build.
The measurement commands fail before starting a worker on other hosts.
[Measurement specification](../../../specs/NN-sensor-gap-cost.md) · [#23807](https://github.com/adhithyan15/coding-adventures/issues/23807)

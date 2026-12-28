# Sensor-gap comparison command

`sensor-gap-bench` runs the repository's fixed native CPU comparisons and
writes machine-readable JSON. It requires Python 3.12 and the matching
repository Python wheels.

```sh
sensor-gap-bench synthetic
sensor-gap-bench uci374 --member energydata_complete.csv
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

The UCI comparison covers one building with artificial masks and is
exploratory. Host timing and memory are unmeasured. See the [command
specification](../../../specs/NN-sensor-gap-bench.md) for boundary details.

The local measurement slice adds an injectable paired timing collector.
`sensor-gap-bench measure uci374 --member FILE` reports that its worker is
unavailable until a launcher is bound. Installed Linux timing and peak RSS
remain pending. [Measurement specification](../../../specs/NN-sensor-gap-cost.md)

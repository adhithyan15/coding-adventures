# GM-NAA I/O batch-monitor profile (Go)

This package implements the pure `gm-naa-io-batch-monitor-v1` profile on the
shared HOS03 Go `Machine`. The historical basis and explicit teaching-model
limits are described in [HOS05](../../../specs/HOS05-gmnaa-batch-monitor.md).
Job results are supplied stimuli; successful and failed outputs are markers.
The package does not execute an IBM 704 program, emulate tape/printer I/O, or
read fixture files.

The BUILD front runs package tests and vet, then invokes a fixture-side replay
adapter. The adapter reads the canonical HOS05 trace outside this package,
enqueues all six stimuli before step one, checks every state/effect, and
restores after step four with exactly two pending stimuli. It continues the
restored queue without reinjection and compares against the direct run.

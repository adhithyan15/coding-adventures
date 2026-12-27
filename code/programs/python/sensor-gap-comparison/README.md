# Sensor gap CPU comparison

This package runs one fixed, bounded synthetic comparison using the repository's
`neural_framework.DenseNetwork`. It checks deterministic model wiring, paired
split keys, scaler isolation, checkpoint replay, update accounting, and
validation-only family selection. The panel is a software fixture, not evidence
of real-building performance or field readiness.

`run_panel` requires explicit task-loader, projector, candidate-factory, and
scorer collaborators. The core has no default container and performs no file,
network, clock, process, or environment access. `create_native_candidate`
uses only the existing native dense network. The fixed schedule trains three
architectures with seeds 7, 17, and 27 for 256 updates each, then keeps only
canonical JSON checkpoints at steps 0, 128, and 256. Each checkpoint is replayed
in memory and its predictions are checked before it is retained.

The task fixtures are newly generated, synthetic coupled-room examples. They
do not model a verified real building. Manifest and source IDs are reproducible
caller/simulator identities, not external provenance attestations. Real data,
HF publication, empirical quality, host latency, RSS, and source or platform
proof remain outside this package.

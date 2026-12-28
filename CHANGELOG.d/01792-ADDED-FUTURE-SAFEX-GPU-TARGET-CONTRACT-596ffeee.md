### Added - future SafeX GPU target contract

Specified target-independent checked pattern semantics with a proposed future
GPU lowering boundary. CPU SIMD and GPU SIMT remain distinct targets. The
contract covers per-record resource/error correspondence, injected device and
asynchronous buffer/submission interfaces, fault providers, artifact/native
instruction/executed-path evidence, and complete-call performance measurement.

This adds no GPU executor, dependency, host authority, performance claim or new
exit gate to the initial CPU implementation milestones.

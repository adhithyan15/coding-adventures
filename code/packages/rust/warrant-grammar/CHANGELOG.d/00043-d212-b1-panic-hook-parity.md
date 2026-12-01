# Investigate B1 panic-hook parity

At B1 PR #20483 head `87aa586a`, the macOS 26 arm64 tuple-native test reported
the `raw_subject_panic_becomes_a_real_error_value` outcome as
`not-deep-equal`: 144 observed bytes against the unchanged 128-byte `raw` heap
bound. Generated `run_main` installs a no-op panic hook, while the filtered
fixture calls `Suite::run_recorded` directly and inherits the default hook.
The default hook runs during the observed unwind, but its contribution to the
overage has not been established.

D212 compares separate fixture children with the production no-op hook and a
deliberately allocating hook. Each child restores its original hook before
assertions. The experiment does not change the production allocator, bound,
panic normalization, native-call count, refusal behavior, or accepted
evidence. Linux results are diagnostic only; the native macOS rerun is still
needed to tell whether hook parity resolves the CI failure.

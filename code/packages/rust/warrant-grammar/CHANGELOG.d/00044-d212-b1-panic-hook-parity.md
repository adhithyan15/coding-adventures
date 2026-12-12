# D212: B1 panic-hook parity controls

At B1 PR #20483 head `87aa586a`, the macOS 26 arm64 tuple-native test reported
the normalized subject-panic outcome as `not-deep-equal`: 144 observed bytes
against the unchanged 128-byte `raw` heap bound. Generated `run_main` installs
a no-op panic hook, while the filtered fixture calls `Suite::run_recorded`
directly and inherits the default hook during the observed unwind. The default
hook runs during that unwind, but its contribution to the macOS overage has not
been established.

D212's Linux A/B used separate fixture children. With the production no-op
hook, the exact registered panic example passed with one native call. A
deliberately allocating hook produced 256 bytes against the same 128-byte
bound, also with one native call. The test restores each original hook before
assertions and diagnostics; the full-writer test pins the normalized panic row
to one heap measurement, one bound check, and zero bound violations. The
fixture keeps the production raw bound and the separate allocating-hook
control. This A/B does not establish whether the default hook caused the full
macOS excess; native macOS validation remains necessary.

No production limit, panic normalization, refusal behavior, native-call count,
or accepted evidence changed.

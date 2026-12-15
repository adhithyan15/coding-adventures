---
category: Native extensions & FFI
---

# A Linux-only native crate must gate host dependencies by target

An affected-package Windows CI run compiled `text-native-cairo`, even though
the implementation and TXT03e contract are Linux-only. Its unconditional
`cairo-rs` dependency invoked `pkg-config` on Windows, where this job does not
install Linux Cairo development files.

Put host-specific build dependencies in Cargo target sections and cfg-gate the
implementation at the crate boundary. Keep the Linux implementation and its
tests intact, and document that other targets use the cross-platform facade
instead. Check that downstream packages already declare the dependency only
for supported targets; target-gating one crate does not excuse unrelated
Windows setup gaps in the build plan.

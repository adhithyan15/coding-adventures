---
category: Testing & coverage
---

# Decoder fuzzers must accept their canonical positive seed

A portable child-status fuzz test built every per-input binding from a POSIX absolute path. On Windows, `filepath.IsAbs` rejected that spelling before the decoder ran, so all four seeds failed in setup. After making the synthetic identity host-native, a second gap remained: status properties were checked only when validation succeeded, which lets a blanket-refusal implementation pass.

Build one synthetic absolute identity with `filepath.Join(f.TempDir(), ...)` before the fuzz callback, and require the canonical valid seed to pass validation explicitly. Keep malformed and oversized seeds as refusal cases. The related cross-platform path rule is recorded in [host-absolute fixture paths](linux-pinned-test-identities-need-host-absolute-fixture-paths.md).

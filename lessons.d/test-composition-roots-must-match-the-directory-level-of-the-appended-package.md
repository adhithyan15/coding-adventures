---
category: Testing & coverage
---

# Test composition roots must match the directory level of the appended package paths

A test appended `scripts` and `packages/.../src` to its repository root, but those directories live under `code`. Its expected-red run failed importing CAS02 instead of the new receiver. Resolve the intended composition root from the real test path, check each appended directory, and inspect the exact missing-module error before treating a red test as evidence. After fixing the root, repeat the pre-implementation run and require the new module itself to be missing.

- Placed here rather than in `chief-of-staff-host-runtime` because this crate
  depends on both `skill-parser` and `host-runtime` in `[dependencies]`. The
  build tool ignores `[dev-dependencies]` and CI is diff-based, so as a
  host-runtime dev-dependency the test would not have run on a PR changing the
  parser -- precisely the PR it exists to catch.

## 0.1.0


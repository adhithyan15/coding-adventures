---
category: Testing & coverage
---

# A Go test fixture using t.TempDir must make the bundle parent private under umask 022

**What happened:** A Go 1.26.1 producer test placed its export bundle under `t.TempDir()`. The test passed with a restrictive local umask, then failed under `umask 022` because the temporary parent was not private and the producer correctly refused it. The original CI log showed the refusal but did not report its umask or directory mode; the 022 mode was reproduced locally.

**Fix:** Use the existing `privateTestDir` helper for producer output parents. It explicitly sets and verifies mode 0700 on Unix. Keep the producer's private-parent check strict; do not make tests pass by weakening production policy.

**Next time:** Run Go producer tests with a normal umask as well as a restrictive one. When a fixture creates a directory the production tool treats as a security boundary, make that directory's mode explicit and assert it before invoking the tool.

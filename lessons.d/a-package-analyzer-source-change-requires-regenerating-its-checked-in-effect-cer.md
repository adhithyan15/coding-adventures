---
category: Supply chain & CI pinning
---

# A package analyzer source change requires regenerating its checked-in effect certificate

**What went wrong.** The exact D168 head changed `ca-assurance-report/src` but
kept the prior `effect_certificate.json`. CI's real analyzer rejected the
checked-in source digest `fa00499d…` because the current source digest was
`bf8f8496…`. The package capability module itself was current; only the
certificate was stale.

**What fixed it.** From
`code/packages/rust/ca-assurance-report`, run the actual capability analyzer
with `--emit-cert effect_certificate.json`, then run `--verify-cert` and the
package `BUILD` gates. Keep the generated certificate intact; do not edit its
digest by hand.

**What to do next time.** Any change to analyzer-digested source requires
regenerating every affected checked-in certificate on that exact source head.
Run `--dir .` from the package directory (or pass that package path explicitly)
and verify the resulting file with the same analyzer. Running `--dir .` from
the Rust workspace root targets the wrong directory; in this repair that
mistake produced an untracked workspace-level `src/capabilities.rs`, which was
removed after inspection.

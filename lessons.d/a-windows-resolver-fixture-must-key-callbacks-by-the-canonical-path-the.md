---
category: Testing & coverage
---

# A Windows resolver fixture must key callbacks by the canonical path the reader opens

The D190 native Windows snapshot tests built package paths from the raw
`t.TempDir()` spelling (`RUNNER~1`), but the production resolver's guarded
reader opened the canonical physical parent (`runneradmin`). Injected mutation
and retarget callbacks keyed by the raw spelling did not fire, so path-count
assertions and some expected refusals were testing a different path. The
unchanged one-second long-manifest regression still passed; the failures were
in test-fixture path identity, not evidence of a slower resolver.

Canonicalize only the trusted top-level temporary fixture directory before
constructing ordinary fixture packages and expected reader keys. For deliberate
symlink/alias or retarget tests, preserve those logical paths and assert the
injected callback fired exactly once before checking the resolver result. Keep a
positive selected-manifest control that proves the reader callback runs once.
Do not add normalization to the production reader or canonicalize the
intentional attack path.

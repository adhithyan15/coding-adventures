---
category: Rust
---

# A package-only Cargo profile belongs in its BUILD command as explicit config

The regex-engine test profile was first added to the shared Rust workspace
manifest even though the optimization was only needed by one slow package. A
neutral boundary fixture describes that workspace manifest, but the active
build selector and package cache path do not apply it to `rust/regex-engine`.
Changing only the root manifest could therefore leave the package unselected
and its cached result stale. It also changed the profile for other workspace
tests that use the named dependencies.

Put package-only profile overrides in the package's `BUILD` Cargo invocation
as explicit `--config profile.test.package.<crate>.<setting>=<value>` arguments
before `--`. This keeps the settings local to the invocation, and the BUILD
change is both selected and hashed with its package. Name every crate and
setting; do not use wildcards or a shared workspace-level profile for a local
optimization. Keep debug assertions and overflow checks enabled unless the
contract explicitly allows otherwise.

---
category: Rust
---

# New diagnostic codes need cases in the exhaustive span registry

Adding parameter-count and parameter-key admission codes compiled and the
existing API cases passed, but the SafeX language diagnostic suite failed:
`Code::ALL` requires every code to have a triggering span fixture. Add small
cases to the central registry as well as dedicated boundary tests. Do not
exclude real input diagnostics from the registry to silence its coverage check.

## Unreleased — 2026-12-26 — LANG108: a null string handle passed to a call

A `str` whose producer always traps is bound to `null`; passed in an `i64`
parameter slot it is now written `0`, so the module links.


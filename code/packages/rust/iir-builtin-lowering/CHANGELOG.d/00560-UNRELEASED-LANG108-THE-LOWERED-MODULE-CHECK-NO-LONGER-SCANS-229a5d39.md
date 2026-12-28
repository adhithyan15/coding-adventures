## Unreleased — LANG108: the lowered-module check no longer scans per call (#24003)

`check_reserved` builds the set of function names once, and asks whether a
callee is shipped by name instead of building the prelude function for each
`call`. The check was O(calls x functions) on untrusted IIR.

The large-module test is a regression check, not a proof of linearity: it
asserts only the result. With 200,000 functions and 200,000 calls in release,
the old code took 169 s on one machine and the set takes 0.4 s.

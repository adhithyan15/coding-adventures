### Unreleased — LANG108: the lowered-module check is linear (#24003)

`check_reserved` builds the set of function names once, and asks whether a
callee is shipped by name instead of building the prelude function for each
`call`. The check was O(calls x functions) on untrusted IIR.


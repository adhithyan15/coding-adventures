# warrant-profile-machine-check-v1

Cases for the **checker** of Warrant `profile machine`, as specified in
[VER04y](../../VER04y-warrant-machine-refines.md) and implemented by slice 3 of GitHub issue
#21618: flat-able types (3.2) and `W0817`, the `set` reservation and typing (3.5), the
`machine` rows (4.3, `W0815`), and the `refines` rows, the wiring-only `abs` evaluation,
coverage and completeness (5.3, 5.4, `W0816`).

One file per case. Line 1 is `-- expect: ok` or `-- expect: W0xxx`; line 2 is
`-- row: <the spec row or rule this case pins>`; a negative case also has `-- phase: parse|check` (the runner enforces the phase the case really fails in, so a parser
refusal cannot satisfy a checker row) and `-- message: <text>` lines, each a substring the diagnostic message must contain. The runner is
`warrant-grammar/tests/machine_checker.rs`; it asserts that the corpus holds at least 180 cases
and that every code in {ok, W0201, W0202, W0203, W0301, W0810, W0811, W0815, W0816, W0817} occurs.

The checker reads types and syntax only. No model body is evaluated here; the evaluation of
`machine` and `refines` is slice 4, and discharge is a later slice. Results are "checked", not proved.

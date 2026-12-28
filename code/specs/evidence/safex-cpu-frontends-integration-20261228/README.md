# Joint CPU frontend and composition qualification

The laboratory tree `ac00d8eabbc335c6791414d10805c58f22b285be`, commit
`efda556fd72979bf6c26e61eb2ac318293fabeec`, merges four exact components:

- Pomsky P0c: `5621a6ba9f124fba47bc88ed97d2c09702489691`.
- Rosie R0c: `0c0cae58a035b0db6fb5bbad3f6deaee2877de2d`.
- SafeX composition regressions: `7eb574c605ebbc2a6397af1947d221f4165cebec`.
- Held generic receipt experiment: `f156f627a8466fe034bd93b9d6d5dc7e42024af8`.

Plain merges preserve both workspace members/dependency entries. The resulting
Pomsky, Rosie and VM package trees are byte-identical to their named components;
there is no additional runtime or grammar change in this laboratory.

On Linux x86_64/Rust 1.100.0, all 65 frontend package tests/doctests pass across
13 suites, including every retained 69,906 Pomsky and 36,669 Rosie class-reference
cell. The four SafeX composition refusals also pass: ambiguity after joining,
aggregate expansion admission, capture-placement restrictions and loader
admission/refusal without fallback. These are the same finite reference cells
qualified individually, not additional independent examples.

Both cargo commands use a private target, one job, no incremental compilation
or debug information, frontend/VM test opt-level 2, overflow checks and debug
assertions. Exact stdout, counts, component/package hashes and source tree are
retained in the manifest and deterministic compressed logs. The old integration
test package's other long campaigns were not repeated by this focused check.

This is functional integration evidence. The receipt experiment remains held
for mixed timing/regressions; no combined release, SIMD execution, whole-language
compatibility, source composition across frontends or capability certificate
follows. Release each reviewed component separately under its actual parent
and CI gates. Inert candidate IR still requires checked VM construction.

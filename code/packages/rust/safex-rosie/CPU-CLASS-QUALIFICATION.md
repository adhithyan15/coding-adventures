# R0c ASCII class CPU qualification

Specification commit `ca8cef4dbe` preceded implementation. This development
slice admits unescaped alphanumeric/underscore lists and strict ranges, solitary
or inside explicit raw braces. Typed conversion preserves their source ranges;
translation produces canonical VM Set IR and always enters the checked compiler.
Aggregate source class items and both lowering walks are independently bounded.

The pinned source checks distinguish duplicate lists and equal/reversed ranges
from accepted class semantics. Historical R0a/R0b observations retain their
original profile identity. Current profiles advance to R0c, and a separate
grammar/source ledger records the change. No captures, cooked/ambient sequences,
PEG choice/repetition, class complement, names or foreign compiler is admitted.

The first package run passed all 19 unit tests, three earlier literal model
tests, one earlier native-observation test, two grammar/ledger tests and two
doctests. A new independent fixture was frozen before official execution:
SHA256 `5bc2cbd8a03ba7a4200dc78a1c06196876b44a02c7f3e33a4e5b14961921729b`,
79 patterns and 36,669 scope/text cells. Its atom memberships are independently
authored; the source parser never generates expected members. New offline tests
compare that model, the frontend and separately assembled checked reference VM
IR, including every ASCII input value, Unicode/NUL, raw compositions and the
punctuation inside `[A-z]`. Official R0c observations and final build/coverage
qualification will be recorded separately before release.

The private build uses one job, no incremental compilation and no debug
information, retaining test opt-level2, debug assertions and overflow checks.
Windows BUILD is not locally executed. Direct-package capability analysis does
not resolve its dependency-boundary G-1 gap. Finite tests are not full Rosie
compatibility, branch coverage or a performance/SIMD experiment.

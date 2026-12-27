# Full-capture comparison and cache lifetime

All 49 judged historical PyPI cases pass complete match/group equality before
timing in all four runs. The order is forward/reverse/reverse/forward, with
five samples per variant and a 2 ms floor on the same 1 MiB text. All four
variants run in one immutable native binary on CPU 0. The production VM has
the landed closure-dispatch and memo-staging fixes; no held capture-storage
or look prototype is included. Exact source, binary, corpus and compiler
identity, all rows, selection logs and quota counters are in [runs.json](runs.json).

These are short diagnostics, not publication-length H1 results or a runtime
optimization. No performance stopping target is used. The following values
are arithmetic means of four per-run medians, in milliseconds.

| Index | Groups | Matches | SafeX full output | PikeVM full output | PikeVM spans |
|---|---:|---:|---:|---:|---:|
| 5580 | 2 | 0 | 279.9 | 85.7 | 83.5 |
| 21464 | 1 | 0 | 158.4 | 76.4 | 69.9 |
| 50273 | 0 | 21,920 | 209.7 | 64.2 | 82.4 |
| 11898 | 2 | 184,553 | 178.6 | 111.7 | 91.2 |

On the match-heavy index 11898, asking PikeVM for the same complete group
output changes the observed SafeX/PikeVM ratio from about 1.96 to 1.60.
This corrects an output-contract mismatch; it changes no SafeX runtime code.
The two no-match capture cases still show substantial matching costs, and
the zero-group index 50273 exposes another cost independent of captures.
Capture handling alone cannot explain every remaining gap.

Across all 49 cases, the unweighted median per-case SafeX/full-PikeVM ratio
is 1.442. Among the 21 cases with capture groups it is 1.550; the 28 zero-group
cases have a median of 1.311. These are descriptive case medians, not a
pooled H1 claim or a pass/fail verdict.

The unweighted median fresh/reused PikeVM cache ratio is 1.009, with changes
in both directions. CPU-quota counters increase in every run, recording
2,278,243 to 3,453,361 additional throttled microseconds. Some span/full-output
controls also reverse direction. These results do not isolate allocation
cost or support small-effect claims. They do not establish that a SafeX cache
API would give a meaningful broad gain. SafeX already reuses its workspace
through the matches in one call; the cache-lifetime difference is across calls.

The capture-heavy failing paths and dense zero-group VM execution remain
useful profiling leads. Existing SlotTables in regex-automata reuse contiguous
state storage, while SafeX retains lazy Rc-backed capture vectors and resource
accounting. Earlier one-group storage prototypes remain held because broader
zero-group regressions outweighed their focused wins. No redesign is released
on the strength of these measurements.

Only the RE2 feature is linked for the H1 selection check; PCRE2 is neither
linked nor invoked. Native RE2 is Ubuntu 20230301-3build1. The benchmark's
capability manifest currently fails validation and the scoped normal oracle
grants still need independent owner review; this evidence is not a package
or whole-graph capability certificate. Raw corpus patterns stay outside Git.

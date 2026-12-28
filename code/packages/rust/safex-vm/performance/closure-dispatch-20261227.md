# Closure-dispatch profiling, 27 December 2026

This diagnostic isolates interpreter overhead. There is no fixed performance
ratio used as a stopping condition. Continue investigating slow individual
workloads even when an aggregate improves.

## Change and correctness evidence

The implementation inlines ordinary closure dispatch and budget helpers,
outlines equality-specific map accounting, and keeps a straight continuation
in a local variable. Only pending alternatives use the existing stack.
Instruction order, priorities, trace events, charges, typed errors and the
conservative workspace reservation stay the same.

Before/after comparison of 5,642 ordinary small cases found identical match
results, captures, step/decode charges, peak threads, workspace/memo telemetry
and typed budget errors. Cases include both capture modes, small match and
decode budgets, and equality-state tracking. The full package BUILD,
formatting and Clippy passed before release preparation.

## Same-corpus timing diagnostic

The uploaded FSE18 artifact matches the original recorded hashes:

- ZIP: `d90fee8a9fc5b8c74e53b3f22cce3777831dcb0bfe1fc77a346e7c474e67f3d7`
- PyPI member: `8be8f414313a270d1444f563e47055aa7dcda57d3c9f15ff6fcb0087f503bd4a`

The trusted benchmark extractor's filtering and seeded ordering produce
63,343 PyPI candidates. The unchanged H1 selection tries 251 patterns,
measures 200, and judges 49 corpus rows plus 18 workload rows (56 distinct
patterns). There are zero engine-agreement failures. RE2 is pinned to Ubuntu
`20230301-3build1`; PCRE2 is linked but is not an H1 search engine.

Both builds use Rust 1.100.0 release defaults, on Linux x86_64. Sampling is
shortened to five samples with a 2 ms floor; texts remain 1 MiB and selection,
judging, iteration sizes and clustered confidence-interval calculation are
unchanged. This is not the original publication-length benchmark.

| SafeX / prefiltered PikeVM time | Before | Dispatch change |
|---|---:|---:|
| All judged rows, median | 1.983 | 1.519 |
| 95% pattern-cluster interval | 1.684–2.140 | 1.275–1.664 |
| Corpus rows | 2.011 | 1.554 |
| Workload rows | 1.972 | 1.342 |
| Dense `find` | 1.943 | 1.275 |
| Dense `is_match` | 2.100 | 1.616 |
| `find_all` | 1.969 | 1.507 |
| Unjudged scan rows | 2.797 | 2.834 |

The scan-row median did not improve in this pair. Small differences need
repeat measurements; aggregate ratios do not establish improvement on every
pattern. See the adjacent JSON for all categories and immutable binary
hashes. No raw corpus patterns are committed.

## Remaining observations

Isolating the VM's public `find_all` from the regex adapter over the 49 judged
corpus cases gave a median wrapper/core ratio of about 1.007 in a separate
short profile. Adapter overhead can matter when many results are retained,
but this did not explain the main median gap. Subsequent profiling focuses on
provisional memo allocation and single-character look interpretation. Those
are separate changes and are excluded from this dispatch comparison.

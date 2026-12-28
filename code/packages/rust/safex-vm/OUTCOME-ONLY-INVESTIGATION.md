# Outcome-only query specialization: held investigation

This branch is not Ready and has no release performance qualification. It layers
SAFEX26 §3.3 onto the ASCII scalar specialization, leaving the semantic IR and
checked plan target-independent. It must remain separate from portable CPU
frontend/conformance work and from default backend activation.

The candidate uses closed static receipt collectors. Ordinary and observed
queries may reject a differing byte length only after complete operation/input,
workspace/start/live and remaining fuel admission. Exact usage APIs retain their
counted execution. A failed proof retains the ordered first-error path. Public
observations distinguish actual rejection from a matching kernel call.

Parent integration `820f53876547fa91a02cecbdfc7e263dab53d068` preserves every own
addition/removal against the new parent. Candidate source
`d7cbf9bf204528660c25ee722ef3131f1c72214b`, tree
`c223b78352bf53e40940fa8dd5ac3c1bff361015`, passed source security review.
Focused trace integrations (5 scalar, 3 CPU, 3 length), formatting and Clippy
passed. The 170,738-case finite/seeded literal matrix now explicitly checks
usage-only collectors and narrowed internal wrappers as well as ordinary,
observed and full-report calls. Boolean comparisons independently exclude
result materialization. Native release checks passed 3 CPU and 3 length public
tests, 8 literal tests, 4 admission/fault tests and the exhaustive mask test.
Earlier dispatch-only full BUILD passed 178 trace / 177 nontrace library tests,
integrations/docs and 11 bounded fuzz tests. The combined source has NOT had full
BUILD or final release review; earlier qualification does not substitute for it.

## Why release is held

The B-A-A-B comparison in `evidence/outcome-only-held-v1/` retains 5,488 raw rows,
per-run medians/ranges, source/compiler/flags and executable hashes for 49 cells.
Against the ASCII-specialized baseline, the 1024-byte block-enabled short/long
medians fall from about 248/237 ns to 24/23 ns. However exact-hit medians regress:
8-byte scalar 58.61 -> 71.32 ns; 32-byte scalar 79.82 -> 110.96 ns;
32-byte block-enabled 51.61 -> 75.59 ns; 1024-byte block-enabled
240.20 -> 282.78 ns. The 1024-byte scalar hit is approximately unchanged.
These local synthetic measurements justify holding the candidate, not a claim
of statistical significance, broad engine ranking or a population speed ratio.
The exact cause of the added same-length overhead is not yet established.

Preserve the data and investigate dispatch/code layout or a narrower design
before reconsidering release. No default changes or performance target justify
shipping the regression. Existing additional capability-analyzer baseline
findings are not waived. Dataset acquisition remains paused.

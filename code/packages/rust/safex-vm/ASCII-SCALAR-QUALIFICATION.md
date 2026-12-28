# ASCII scalar comparison: qualification scope

Complete package and native qualification passed; finishing evidence and
documentation receive independent exact-tree review before release.

SAFEX26 §3.1.1 specializes only the already checked K1 ASCII whole-text literal.
It changes no plan eligibility, default/backend choice, IR or CPU block width.
The bounded scalar comparison reads one byte after ordered fuel admission.
An ASCII equality proves the next UTF-8 boundary; a non-ASCII leading byte
cannot equal an ASCII literal and returns without advancing. EOF is checked
before a missing-scalar charge. End/Match, spans and output conversion are shared.
Logical decode counts describe reference events, not physical decoder calls.

## Functional and native evidence

Source `0110c8ac7347aa252dd837015c549c717f014703`, tree
`35b5fe3c189f33c07c778a7751376d3f186875d6`, passed independent source review.
The new leading-region test covers 128 ASCII literals against 179 valid inputs
(all 128 ASCII values plus 51 distinct multibyte leading regions), under four
budget settings: 91,648 cases. It compares the independent event model,
reference, scalar and block-enabled execution. The existing 77,042 finite and
2,048 seeded cases remain, totaling 170,738 differential cases in these domains.
Workspace is still a separately qualified shared reference model, not an
independent memory proof. A high-bit-folding control produces a false match and
changes a typed-error prefix; both are detected. Existing controls remain.

Focused trace tests, public scalar/CPU integrations and all-target trace Clippy
passed. A fresh optimized x86-64 artifact passed three public CPU tests, eight
literal/model tests and the exhaustive mask/byte-pair test. Its matching block
kernel still has six SSE2 instructions through return. This scalar change does
not introduce SIMD, establish instruction optimality or qualify another target.
Complete `bash -e BUILD` passed: 176 trace-enabled and 175 non-trace library
tests, all integrations/documentation and 11 bounded non-trace fuzz tests.
Formatting, all-target trace Clippy, frontend compatibility, dependency policy
(71 names / 1,896 manifests), CI-S17 and lesson validation passed. Ignored long
campaigns and measured line coverage are not newly claimed.

## Exploratory comparison

The [manifest](evidence/ascii-scalar-v1/manifest.json),
[protocol](evidence/ascii-scalar-v1/PROTOCOL.md) and
[per-cell results](evidence/ascii-scalar-v1/summary.jsonl) bind sources, compiler,
flags and artifact hashes. Four compressed raw runs preserve all 5,488 samples
from 49 synthetic cells. Each variant has 14 samples per cell in B-A-A-B order.
Do not pool the cells into corpus coverage or engine-wide speed. Exact-hit
scalar medians below are nanoseconds per call:

| ASCII bytes | Before | Byte comparison |
| --- | --- | --- |
| 8 | 71.48 | 51.21 |
| 16 | 92.28 | 70.52 |
| 17 | 92.11 | 66.87 |
| 32 | 113.34 | 78.06 |
| 64 | 174.44 | 120.03 |
| 256 | 568.27 | 345.51 |
| 1024 | 1981.40 | 1229.08 |

For 1,024-byte hits, the scalar median changed from approximately 1.98 to 1.23
microseconds in this local diagnostic. Ranges, separate run medians and unchanged
reference/regex controls are retained. Setup, cold behavior, hardware counters
and broad task coverage are not measured. This does not solve wrong-length
prefix work; that is a separate outcome-only observation slice.

## Existing analyzer limitation

The additional analyzer exits 1 with 32 pre-existing findings and byte-identical
output to the prior M3 scan: build/test host operations and unanalysed path
redirects remain unresolved. No unsafe code, assembly, FFI, dependency or host
service was added. This note is no capability certificate or gate waiver.

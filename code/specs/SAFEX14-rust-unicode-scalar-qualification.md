# SAFEX14: Rust Unicode-scalar primitive qualification

## Status and scope

This is the spec-first qualification plan for issue #21196. It qualifies a
fixed primitive layer of the checked Rust regex engine over the Unicode scalar
universe and checks UTF-8 byte spans after independently quoted scalar
prefixes. It does not establish all-source grammar conformance, all-pattern
semantics, arbitrary-input correctness, Unicode normalization, locale rules,
or a universal SafeX assurance tier. It adds no accepted pattern syntax.

The candidate under test is the exact integrated checked compiler and bounded
boolean runtime: [`SAFEX00-checked-pattern-language.md`](SAFEX00-checked-pattern-language.md),
with source-level diagnostics defined by
[`SAFEX13-rust-compile-diagnostics.md`](SAFEX13-rust-compile-diagnostics.md).
The test-only expected-value implementation is independent of production
parsing, rendering, compilation, VM instructions, and host regex libraries.

This document defines a separate opt-in Rust integration-test target. Ordinary
`cargo test -p regex-engine` does not silently gain a million-scalar loop.
The full qualifier is invoked explicitly with:

```sh
cargo test --locked -p regex-engine --test safex_unicode_qualification -- --ignored --nocapture
```

The target contains a short, ordinary negative-control test and one ignored
full-domain test. A release-mode run may be used for the full qualifier only
when the command, profile, toolchain, source commit, and output are recorded;
it must not be called a pass when it was skipped, filtered out, interrupted,
or run only on the ordinary controls.

## Scalar domain and independent case construction

The domain is exactly the Unicode scalar values
`U = { cp | 0 <= cp <= 0x10FFFF and cp not in 0xD800..=0xDFFF }`. The test
streams code points in ascending order and creates each scalar with
`char::from_u32`; it never materializes the domain or a per-scalar case list.
The expected scalar count is 1,112,064. It independently counts the UTF-8
width of each scalar during the actual loop and asserts this distribution:

| Scalar UTF-8 width | Expected count |
|---:|---:|
| 1 byte | 128 |
| 2 bytes | 1,920 |
| 3 bytes | 61,440 |
| 4 bytes | 1,048,576 |
| **Total** | **1,112,064** |

The width totals are derived from the disjoint ranges U+0000..U+007F,
U+0080..U+07FF, U+0800..U+D7FF plus U+E000..U+FFFF, and
U+10000..U+10FFFF. They are expectations, not substituted run receipts: the
test increments checked counters from each visited scalar and reports the
observed values.

For each scalar `c`, a test-only renderer builds these sources from code
points, not from the production parser or a regex package:

1. A literal source `L(c)`: emit `c`, prefixing a backslash only when `c` is
   one of SAFEX00's outside-class escaped metacharacters
   `. ^ $ | ? * + { } ( ) [ ] \\ -`.
2. A positive singleton class `[C(c)]` and a negated singleton class
   `[^C(c)]`: emit `c` as a class scalar, except encode `]`, backslash, `-`,
   and `^` with their exact standalone SAFEX00 `class_escape` spelling.
   Escaping `^` even when it is not required is permitted by this renderer;
   raw `[` remains a class scalar.
3. The fixed dot source `.` is compiled once. Its expected predicate is
   `c != U+000A`; no other line terminator is excluded.

The renderer is a small table-driven grammar-context quoter. It has dedicated
tests for every escaped metacharacter and class escape, and positive controls
for raw class `[` plus NUL and LF. It must not call the production escape
helper, `Regex::escape`, a host regex parser, or an equivalent utility. Each
generated pattern is checked with the public checked compiler under the
published default finite limits. A compile refusal is a failed case, never a
skip or an expected scalar exclusion.

## Primitive denotation and operation matrix

The expected result is defined directly on one Unicode scalar, without a
second regex engine. For each `c`, choose a deterministic valid distinct
scalar `d`: the next scalar value, skipping the surrogate interval, with
U+10FFFF wrapping to U+0000.

| Pattern family | Input and operation | Expected result |
|---|---|---|
| `L(c)` | `FullMatch(c)` | true |
| `L(c)` | `FullMatch(d)` | false |
| `L(c)` | `Search(LF + c + LF)` | true |
| `L(c)` | `Search(d)` | false |
| `[C(c)]` | `FullMatch(c)` | true |
| `[C(c)]` | `FullMatch(d)` | false |
| `[C(c)]` | `Search(LF + c + LF)` | true |
| `[C(c)]` | `Search(d)` | false |
| `[^C(c)]` | `FullMatch(c)` | false |
| `[^C(c)]` | `FullMatch(d)` and `Search(d)` | true |
| `.` | `FullMatch(c)` | `c != LF` |
| `.` | `Search(LF + c + LF)` | `c != LF` |

The LF-delimited search input makes the interior scalar the only possible dot
match. Literal and positive-class searches use the same surrounding input to
prove a scalar is found away from either end; their negative search uses only
`d`, so literal LF cannot accidentally match a delimiter. No assertion about
thread priority, match extent, captures, or iteration is made. Each boolean
call uses an independent `MatchLimits::default()` operation budget; the
qualification's aggregate counters account for the number of completed calls
and do not imply that one call's budget is shared across the entire domain.

This matrix yields 13 boolean calls per scalar and four checked compiles per
scalar (literal, positive class, negated class, and one diagnostic source),
plus one dot compile. The implementation records scalar visits and complete
scalar cases separately, as well as compile attempts/successes, boolean
calls/completions, and compile/runtime error categories. It must finish with
exactly the derived scalar total, all expected per-width counts, 4,448,257
compile attempts, and 14,456,832 completed boolean calls. Counters use
checked arithmetic. Any error, mismatch, unexpected resource refusal,
overflow, missing scalar, duplicate scalar, or count mismatch fails the
qualifier.

## UTF-8 diagnostic offsets

For each scalar, independently form `L(c) + "\q"`. The trailing unknown
escape is the first rejected syntax after the valid literal prefix. The
expected category is `Unsupported`, ID `SFX-REJ-004`, and span is the half-open
UTF-8 byte range
`L(c).as_bytes().len() .. L(c).as_bytes().len() + 2`. The test compares the
typed diagnostic ID and exact `SourceSpan`; it also checks that the reported
slice is exactly the final two marker bytes and both boundaries are valid
UTF-8 boundaries. The expected start is computed from the independent
renderer output's actual encoded byte length, never from scalar count or a
fixed-width assumption.

This checks the offset mapping for every scalar width, including cases where
literal quoting itself adds an ASCII escape byte. It specifically includes
NUL, LF, each UTF-8 width boundary, the scalar immediately before and after
the surrogate gap, Unicode noncharacters, and U+10FFFF. These named witnesses
are also asserted in a short ordinary test so important boundaries remain
visible when the opt-in full run is not scheduled. The full test's offset
counter must be 1,112,064; partial coverage is reported as incomplete.

## Bounded memory, witnesses, and reporting

The full run holds only the current scalar, its different scalar, a fixed
number of short source/input strings, two compiled patterns at most, fixed
width counters, and a bounded witness array. It does not collect source
strings, compiled patterns, inputs, per-scalar outcomes, or reports. On a
mismatch, retain at most 16 witnesses, each encoded as scalar hex, pattern
family, expected/actual value or error ID, and expected/actual byte span; do
not retain the source string or match results for the domain. The final line
reports profile, source revision, total attempted/completed scalar count,
actual UTF-8-width counts, compile and boolean-call totals, offset-case
total, error/refusal/mismatch counts, bounded witnesses, and elapsed time.

For a source compile or match failure, record a bounded witness and continue
with any remaining independent families for that scalar; do not fabricate
boolean outcomes when compilation failed. Print an `EXHAUSTIVE PASS` marker
only after the complete scalar traversal and all family/counter checks agree.
Any failure prints `FAILED` with actual visited and fully completed scalar
counts and never emits the pass marker. A process that stops before the marker is incomplete, even if the
stdout contains many passing cases. A filtered, ignored, refused, resource-
limited, or partial execution is not exhaustive evidence.

## Negative controls and ordinary controls

The ordinary short test demonstrates that the oracle comparison catches each
relevant class of wrong result at the intended boundary:

- Dot-LF: supply a deliberately wrong `true` candidate for `.` on LF; the
  comparison must reject it.
- Class membership and negation: invert the singleton membership result for
  `c`, and invert the negated-class result for `c`; each candidate must be
  rejected independently.
- UTF-8 offsets: for source `é\q`, the expected marker span is `2..4`; a
  deliberately reported scalar-index span `1..3` must be rejected. For an
  escaped ASCII metacharacter such as `.` the literal-prefix byte count is
  two, not one, and the corresponding wrong `1..3` marker span is also
  rejected.

The controls test the comparison and expected-value helpers, not the engine's
full-domain behavior. The full qualifier separately exercises the real
checked parser/compiler/runtime on all generated sources and scalar inputs.

## Pilot and execution layout

A scratch release-mode pilot was run against the integrated candidate before
selecting the layout. It streamed a width-stratified 7,048-scalar sample (all
128 one-byte and all 1,920 two-byte scalars, plus 2,500 distinct three-byte
and 2,500 distinct four-byte scalars), performing 28,193 checked compile
attempts, 91,624 boolean calls, and 7,048 trailing-marker offset checks. It
completed in 23 ms on the local pinned Rust toolchain. This is a layout/cost
pilot only: the sample is not exhaustive evidence and its elapsed time is not
a correctness claim. It suggests the streaming full-domain layout is
practical, but does not justify charging every ordinary package test run for
the full domain. Therefore only the short controls run in the normal test
target; the million-scalar qualifier remains explicit and opt-in.

The pilot harness and output are retained outside the repository in
`/workspace/safex-warehouse/unicode-pilot-evidence/`; they are not inputs to
the full test or its oracle. The full implementation must record its own
actual toolchain, profile, exact source commit, invocation, output, counts,
and completion marker. Pilot ratios must never replace those run results.

## Omissions and evidence boundary

This qualification does not test every SafeX source, arbitrary concatenations,
all ASTs, all runtime strings, normalization equivalence, grapheme clusters,
case folding, locale, Unicode properties, boundaries, captures, replacement,
or all diagnostics. It does not show that a native fallback is absent, prove
all possible byte spans, or establish all-input correctness. The source and
API bounded oracles remain separate required evidence. Results apply only to
the exact integrated Rust engine revision and the cases specified here.

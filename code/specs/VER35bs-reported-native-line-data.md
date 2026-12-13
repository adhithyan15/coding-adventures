# VER35bs — Bounded reported native mapped-line data

#21300 continues VER35br's low13/55function and152/959mapped-line result. Before
isolated detailed export, add a host-free independent receiver for the pinned
LCOV line-only shape emitted with `--skip-functions` and without summary-only.
Reuse VER35bl's exact source/summary admission; no native tools/profiles/ELF
are executed or parsed, and existing runtime commands/results stay unchanged.

`ver35_native_coverage_lines.decode_native_lines(payload, *, source)` accepts
exact immutable report bytes<=256KiB and source bytes under VER35bl's64KiB,
UTF-8/no-NUL profile. Require exactly one source record at the existing fixed
producer path, FNF/FNH, then1..4096DA records, BRF/BRH/LF/LH/end_of_record and
one final LF. No extra source/function/branch/checksum/unknown record, CR,
whitespace, suffix or unsupported ordering is accepted. Build the normalized
eight-record summary by removing only DA rows, and independently decode it
through VER35bl. Do not relax its branch-zero/source/total/function guards.

Each DA record is exactly `DA:<line>,<count>`. Line is canonical positive
decimal<=10digits, no sign/whitespace/leading zero, <=physical source lines;
all line IDs must be unique and strictly increasing. Count is canonical
unsigned decimal<=20digits and <=uint64max, zero permitted. Before count/line
conversion enforce these token lengths. Actual DA row count and positive-hit
count must equal independently admitted LF/LH. Bound total report and rows
before constructing the immutable result; this reports only mapped lines,
never guesses what uninstrumented/comment/unmapped source means.

Return frozen original report bytes, normalized typed summary and immutable
ordered `(line,count)` tuples. Descriptions retain only report/summary/source
identities, reported summary counts, mapped/hit counts and bounded uncovered
mapped line IDs, with reported-data-only scope. Preserve unmeasured branch/
region/compiler-library, unestablished instrumented/production/semantic binding
and unauthenticated/unevaluated origin/capability/eligibility states from the
summary receiver. A fabricated internally consistent100%report may decode as
data; never claim native execution or validated mapping completeness.

Controls cover exact byte/source/framing/order/type/record/row/token boundaries,
zero and uint64max counts, strict sorted unique source lines, DA-vs-LF/LH
disagreement, malformed/duplicate/additional sources/function/branch rows,
frozen results, pure import/computation with denied host backends and fixed
refusal privacy. Meaningful coverage, full VER35/registry/Ruff/docs/lessons/
changelog checks and independent exact-head review before push. Separate
future isolated detailed export must own source/ELF/profile/tool context and
compare normalized summary bytes with the existing actual summary. No CLI,
host adapter, runtime/profile/command change or actual detailed export in this
slice; no package/registry/key/account action. F13 remains unavailable.

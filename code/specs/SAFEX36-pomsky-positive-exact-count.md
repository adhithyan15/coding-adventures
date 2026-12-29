# SAFEX36: Pomsky positive exact-count ASCII literals

## 0. Scope and status

Implemented and qualified for finite CPU Boolean/selected-span cases; see
[EXACT-COUNT-QUALIFICATION.md](../packages/rust/safex-pomsky/EXACT-COUNT-QUALIFICATION.md).
A finite official reference collection contains 48 sources, 84 child
invocations, 282 text observations and 846 scope cells; its independent data
audit passed, and the package tests run all of it through this frontend. Sections
5 and 6 record the obligations set before implementation. No performance,
full-compatibility or release claim is established.
This is a NEW opt-in extension of [SAFEX27](SAFEX27-pomsky-frontend.md), pinned to
Pomsky v0.12.0 commit `7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3`.
Existing entry points, profile IDs, defaults, accepted inputs and refusals stay
unchanged. No new dependency, host capability or execution backend is proposed.

The new profile admits an entire source consisting of one quoted, nonempty,
decoded printable ASCII literal followed by one exact-count suffix `{N}`.
`N` is canonical ASCII decimal 1 through 256. Only SPACE (U+0020), TAB,
CR and LF trivia may surround tokens; comments and every other trivia kind
are refused even if shared lexical tooling recognizes them. The decoded body
is limited to U+0020 through U+007E. Existing
single-quoted/raw and double-quoted/cooked literal rules remain authoritative;
an escape which decodes outside that repertoire is refused by this profile.

Zero, signs, leading zeroes, Unicode digits, ranges/commas, greedy/lazy labels,
stacked suffixes, comments, sequences, groups, classes, choices, captures and
nested repeats are outside this initial profile. These are subset refusals,
not claims that upstream rejects all of them. An empty body is refused even
with a positive count. CR/LF, NUL and Unicode need separate emission evidence.
The count repeats the WHOLE decoded literal: `'ab'{2}` denotes `abab`, not
`abb`. No general PEG, capture or nullable-repeat compatibility is claimed.

Diagnostic categories were specified at implementation. Within a source the
shared parser otherwise accepts, a count of exactly `0` is
`UnsupportedSemantics`, a leading zero is `Syntax` (upstream refuses it too),
and a count or digit length above its limit is `AnalysisLimit`. In a source the
parser rejects, such a count is `Syntax` only when it directly follows a `{`
that is the first token or follows a quoted literal; elsewhere the number may
belong to Pomsky syntax outside this profile (`U+0041`, `::0`, `.{300}`,
`x{1000}`), so the refusal is `NotImplemented`. Unterminated quotes are `Syntax`.
Unbalanced or nested braces are `Syntax` within the five-token ceiling (four
terminals plus end of input) and when no second count is met first; a source
over that ceiling, or one whose second count comes first, is `NotImplemented`.
No budget category is used for a refusal that no caller limit could change.

## 1. Pinned source and reference obligations

The pinned upstream `pomsky-syntax/src/parse/parser_impl.rs` (repetition parsing,
lines 328–438) attaches repetition to an atom and makes `{N}` a fixed bound;
its general brace-number ceiling is 65,535. `parse/parser.rs` lines 177–188
performs bounded numeric conversion. `lexer/tokenize.rs` lines 133–140 rejects
multi-digit leading zeroes and recognizes ASCII digits. These are source
anchors, not fresh executable observations. Stable URLs use the commit above.
The same pin's `pomsky-lib/src/exprs/repetition.rs` compiles the whole child,
groups it when needed, emits equal bounds as `{N}` and omits `{1}`. Its
`regex/optimize.rs` also simplifies exact-one repetition. These source reads
do not establish emitted-output or matching parity; fresh captures remain
mandatory and shipping translation retains its own Repeat node.

The existing retained official compiler binary may be used only after its
actual bytes and acquisition identity are rebound in a PRIVATE inventory.
Collect NEW bounded captures from unchanged source with explicit Rust flavor,
structured output, compile status and diagnostics. Existing literal/choice
observations do not qualify repetition. The repetition-specific upstream
optimizer/emitter must be inspected or its output captured before assuming
how grouping or literal emission behaves. Existing per-literal CR behavior
must not be generalized across repeated copies; this initial repertoire avoids
that issue rather than changing literal normalization.

Use the existing separately pinned Rust-regex host matcher and reviewed scope
wrappers for WholeText, AtStart and Search. Preserve compiler rejection, host
refusal, timeout, protocol failure and no-match as distinct outcomes. Retain
actual selected byte spans and root capture projection; named captures remain
unsupported. Upstream regex output never enters shipping translation or serves
as a fallback. No CLI execution or capture collection belongs to the spec-only
phase.

## 2. Proposed explicit interface

Add separate `parse_exact_literal`, `translate_exact_literal` and
`compile_exact_literal` entry points, with profile ID
`pomsky-v0.12.0-exact-ascii`. Names are new; existing public structs must not gain
required fields that break callers' struct literals. Introduce an independent
`ExactLiteralLimits`/`ExactLiteralOptions` wrapper using the existing source,
VM and scope contracts, plus explicit count/preparse/AST/storage/traversal
limits. A typed, read-only exact-literal syntax value retains body/count/full
source spans. The translation remains an inert Pattern, never an executable
certificate. `compile_exact_literal` always invokes normal CheckedPattern
construction. Existing scope defaults remain unchanged; the new wrapper uses
WholeText unless the caller selects AtStart or Search.

## 3. Grammar and staged admission

Use canonical grammar-tools tokens/grammar, the shared exact-range bounded
lexical coordinator and GrammarLexer/GrammarParser. Recognition is equivalent
to `source = literal count_suffix` with `count_suffix = LBRACE COUNT RBRACE`,
and the shared parser's mandatory terminal EOF check. No handwritten parallel
recognizer, regex parsing/transpilation, unchecked CST assumption or generated
output shortcut is allowed. Grammar projection/generation occurs only in the
implementation phase after this plan and reference protocol are reviewed.

The token grammar also has an `UNTERMINATED` token, added after review: an
unclosed quote takes the rest of the source. Without it every later quote
restarted a failing scan to the end, so lexing was quadratic and unpriced. It
is the second of two catch-all tokens that no grammar rule references.

Admission stages remain independent and ordered:

1. Existing source-byte, piece (including trivia/EOF), descriptor and coordinate
   work limits apply before copying. Caller budgets are attenuated by hard
   ceilings; they do not grant broader source or host authority.
2. An independently priced pre-CST token traversal admits token ranges and
   punctuation nesting before GrammarParser. Each visit is charged before its
   work. The grammar has exactly four significant terminals plus EOF. A derived
   hard ceiling of five significant tokens bounds fixed stack metadata before
   parser construction; longer token streams are outside this profile. This is
   an admission ceiling, not a replacement recognizer: every accepted source
   must still pass the shared GrammarParser and terminal EOF check.
   Whitespace eligibility relies on the fixed canonical SPACE skip rule and
   shared coordinator partition contract, rather than a second unpriced trivia
   byte scan. Unknown whitespace remains a visible OTHER token. Count tokens have an independent digit bound at most three; quoted
   digit/brace contents are not punctuation/count tokens. Decimal accumulation
   is checked and bounded. Before GrammarParser, the same pre-CST ledger also
   prepays one further visit per count byte for later bounded source/CST count
   correlation. That correlation consumes its credit without another charge;
   it does not rescan or re-accumulate the numeric value. A very long digit token is refused before integer,
   AST or diagnostic allocation (the shared parser sees only its kind, with the
   text cleared, to classify the source around it); errors use bounded static text and exact
   admitted spans. Parser recursion/depth retains its independent hard limit.
3. CST-to-AST conversion validates each expected rule, ordinal, kind and exact
   source range. Admit AST nodes, child-slot/storage bytes, decoded literal
   bytes and conversion work BEFORE allocation/copy. The admitted AST has one
   literal plus one exact-repeat node. Printable-ASCII eligibility and decoded
   width are accumulated within the charged decoding walk, not a second
   unpriced scan. Digit accumulation uses the already charged digit visits.
   Count must be positive and at most the caller's `max_count`, attenuated by hard 256; caller zero refuses all counts.
4. Independently check decoded body length times N, with checked arithmetic,
   against a configurable expanded-match-byte ceiling (proposed default/hard
   64 KiB for this slice). This ledger does not replace written/decoded source
   limits. Independently bound translation visits/edges/bytes and IR nodes;
   caller limits can refuse even this two-node candidate. The unit charges below apply before each visit/copy; no unpriced counting pass.

Proposed independent new wrapper defaults/hard ceilings are: count 256/256,
count digits 3/3, pre-CST work 65,536/131,072, CST conversion visits 256/1,024,
semantic decoding work 128 KiB/128 KiB, semantic AST nodes 2/2, logical AST bytes 128 KiB/128 KiB, expanded match bytes
64 KiB/64 KiB and lowering traversal work 256 KiB/256 KiB. Caller zero refuses
work requiring that resource; no limit resets at a stage boundary. Existing
source and VM limits remain independent. Logical AST storage charges decoded
bytes plus 64 bytes per semantic node and 8 per child edge. Pre-CST charges one
per token/trivia/EOF visit plus one per count digit examined. CST conversion
charges one before each CST node/edge visit. A separate `max_decoding_work`
ledger charges one before examining each literal-interior source byte
(including both bytes of an escape) and one before copying each decoded byte.
ASCII eligibility and decoded width are accumulated in those same charged
visits. The ledger is independent of decoded-literal-byte/storage ceilings,
pre-CST work and lowering work; no stage reuses another stage's credit. Its
default and hard ceiling are 131,072 units. Caller zero refuses every nonempty
literal before decoding/copying; exact and one-under tests must cover raw and
cooked literals. For raw `'ab'`, decoding costs four units; for cooked
`"a\\b"` (decoded `a\b`), its four source bytes plus three decoded bytes
cost seven units. These fees do not change lowering's separate `2*(L+3)`.

### One-pass semantic decoding and exact AST storage

Do not size the decoded body by scanning raw literal bytes before decoding.
After constant-size CST shape/count checks, admit two semantic nodes and their
one logical edge (136 fixed AST bytes) before `String::new` or any reservation.
The empty string itself allocates no buffer. Then examine the raw interior
exactly once. Before each source-byte read, charge decoding work; in that
same walk validate ASCII/escapes, correlate the admitted source and CST token
bytes, and accumulate decoded length L. Before each decoded-byte reservation
and copy, admit its decoding fee, literal-byte allowance and next exact AST
storage byte, and check the next length times N. Use fallible reservation only
after those checks. On failure drop private partial data; return no partial AST.

There is no `reserve(R)`, raw sizing pass, separate ASCII scan, unpriced
whole-token string comparison or later raw rescan. If implementation introduces
an extra walk/comparison, its actual bytes require additional prepaid decoding
work; earlier lexer fees do not pay for it. With R interior source bytes and L
decoded bytes, this one-pass plan costs exactly R+L decoding units and admits
exactly L+136 logical AST bytes. For cooked `"a\\b"`, R=4/L=3: work7 passes
and6 refuses; AST storage139 passes and138 refuses. Raw `a\b` has R=L=3 and
costs6 with the same139 storage. Lowering still separately pays2*(L+3) from the
already-owned decoded body, then admits all IR emission work/storage below.
Non-ASCII refusal spans use admitted UTF-8 boundaries, such as the full literal
range; an interior byte offset must never become a split-codepoint diagnostic.

Lowering performs two explicit admitted walks, each charging one per semantic
node, child edge and literal byte examined/copied. No multiplication by N is
hidden in these frontend ledgers; core expansion is separately charged by the
normal VM compiler. Exact boundary tests must derive these prices from this
contract rather than guessed emitted instruction counts.

### Whole-candidate emission admission

For decoded body length L, sizing costs L+3 (two semantic nodes, one edge,
L literal bytes). After that sizing walk and before constructing any candidate
IR arena, reserving its nodes/edges, or cloning the literal string, preadmit the
ENTIRE remaining emission fee L+3 and logical IR storage L+136 (two 64-byte
node slots, one 8-byte edge and L owned bytes), plus both IR nodes. The new
independent IR-storage default/hard ceiling is 128 KiB/128 KiB. Checked count
and expanded-width admission also precede these reservations. A refusal here
must observe zero candidate arena/edge/string reservations in owned controls.

Successful translation costs exactly 2*(L+3), unchanged from the two-walk
model. The emission walk consumes its prepaid credit; it does not charge that
credit again. Admission is one whole-candidate operation, not a succession of
per-node checks which can allocate before discovering a later shortfall. Test
exact total and one-under, and a wrong-order fault which allocates before the
complete remaining work/storage admission. Logical storage is not exact RSS
or allocator-overhead certification.

Node/storage/traversal failure may not create partial public syntax/IR or a
negative match. No vectors/strings proportional to N are allocated in the
frontend. Allocation failure handling and logical budgets are distinct claims.

## 4. Target-independent IR and composition boundary

Emit one Literal child and `Repeat { child, min: N, max: Some(N), lazy: false }`,
with original body and repetition source spans. Keep Repeat even for N=1;
do not String.repeat, flatten to adjacent source fragments, duplicate child
IDs in a Seq, reset a ledger per copy, or cache a prechecked fragment.

Core original-tree/depth, policy, repeat, compile-work/program-byte, ambiguity,
capture and runtime budget checks remain mandatory. In particular a caller's
lower VM max_repeat or compile budget still yields its ordinary typed core
refusal; frontend admission does not certify core acceptance. No target width,
SIMD hint, native executor or default selection change is introduced.

No textual SafeX snippet composition or new loader is introduced. A consumer
of inert IR must recompile the complete joined Pattern. Preserve the existing
linked-snippet regressions: independent lint does not authorize an ambiguous
join, shared expansion admission is not reset, hidden captures keep placement
checks, and loader refusal has no fallback. Future capture or broader-repeat
features must not normalize away those checks. This profile itself rejects
capture syntax.

## 5. Test-first and reference plan

After independent spec/reference-plan review, freeze a small finite matrix
before implementation. Cover body lengths 1, 2 and 4, printable space, quote
and backslash; counts 1, 2, 3, 8, 16 and 256; empty, short, exact, overlong,
prefix/suffix, early and late misses under all three scopes. Multi-character
bodies expose incorrect binding/grouping. An independent model compares bytes
N times without using frontend AST, lowering or emitted regex.

Refusal tests cover 0, 257, leading zeroes, signs/Unicode digits, oversized
count tokens, missing braces, trailing tokens, stacked/ranged/lazy syntax,
empty/control/Unicode/NUL bodies and excluded expression categories. Large
65,535/65,536 tokens are shipping parse/admission tests only; do not expand
large upstream patterns merely to mirror its parser ceiling. Test independent
source/piece/descriptor/preparse/depth/AST/storage/count/product/translation/
IR/core limits at exact and one-under boundaries, including VM max_repeat
below admitted N. Preserve original literal/class/choice suites.

Owned private faults should expose omitted count/product/work/storage checks,
malformed CST ordinals/ranges, repetition applied to the last scalar, incorrect
bounds, premature simplification and constructor bypass. No globals, imported
state monkey patching or public fault activation. Compare ordinary, Boolean,
Usage and reported operations against same-IR checked Reference execution,
including finite typed resource/error-prefix cases. Official engines do not
promise SafeX fuel or allocation equivalence.

Release evidence needs source-bound tests/coverage, actual upstream capture
identities, grammar projections, typed diagnostics, scoped capability and
repository policies, independent review, and explicit gaps. This specification
establishes no compatibility percentage, coverage outcome, performance gain or
release readiness. Rosie repetition and fixed-width subtree repetition remain
separate future proposals because cooked token boundaries and PEG commitment
require their own semantic contracts.

## 6. Frozen bounded reference-runner contract

Reference execution remains gated on independent review of the exact runner,
helper bytes, limits, pinned executable, source matrix and matcher bindings.
No implementation, oracle CLI or capture execution is authorized merely by
this specification. Reuse the already reviewed bounded concurrent-drain helper
only after an exact helper-hash and limit rebind recorded LOCAL to the new
experiment. A helper change requires a fresh review and fault controls.

Per child: source input at most 64 KiB; aggregate matcher payload at most
1 MiB; wall deadline 5 seconds; hard CPU limit 3 seconds; address space
512 MiB; stack 8 MiB; 32 open files; file size 1 MiB; core size zero; stdout
256 KiB and stderr 64 KiB. The emitted-regex semantic limit is additionally
192 KiB. Every pipe read is at most the smaller of 8 KiB and remaining room
plus one sentinel byte; crossing either output bound is an incomplete
observation. Limits apply to compiler and matcher children independently.

One collection: at most 48 sources, 16 texts per source, three explicit scopes
and 192 sequential children (compiler plus batched scope matchers). Total
wall deadline 180 seconds; accounted reaped-child user+system CPU at most
120 seconds; combined admitted stdin at most 2 MiB; retained stdout at most
8 MiB and stderr at most 1 MiB. Before a child, reserve its full 5-second wall
and 3-second CPU envelopes and full stdout/stderr caps against remaining total
budgets; settle actual consumption once, without double accounting. Remaining
input/output admission and the total deadline are checked before process
creation. No new child starts when its complete envelope does not fit. These
ceilings permit early incomplete collection; they do not promise all planned
cases will run.

Use shell-free argv and exact closed stdin through an admitted regular file,
explicit executable identity, minimal fixed locale environment, closed
unrelated descriptors, a new process group/session and OS resource limits.
Drain stdout and stderr concurrently/nonblocking for the ENTIRE child life,
including after the leader exits while descendants retain a pipe. Never use
unbounded communicate/capture_output or wait for exit before draining. At a
child/global deadline, output/CPU/resource refusal, protocol failure or external
cancellation, kill the active child's process group, close owned streams and
reap the leader on every path. Never retry automatically or turn incomplete
output into no-match. Preserve typed refusal/status and bounded successful
raw bytes; partial-byte availability on helper exceptions must be documented
truthfully rather than invented. An outer supervisor tracks the active group
and total deadline/cancellation. OS descendants, kernel uninterruptible waits
and loader behavior are not certified sandbox bounds by these counters.

Before reference execution, owned helper/runner controls must cover output
flood on each pipe, simultaneous output, stdin backpressure, nonzero exit,
malformed/duplicate output, deadline/cancellation, descendant-held pipes,
wrong binary/helper identity, total-budget exhaustion and kill/reap cleanup.
Controls and exact source inputs are frozen and reviewed without claiming
upstream compatibility or performance from their success. Per-process CPU
and wall bookkeeping is not API latency evidence. Public summaries contain
only source identities, numeric outcomes and limitations; operational records,
private artifact filenames and hashes remain local.

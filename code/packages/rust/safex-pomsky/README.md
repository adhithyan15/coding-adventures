# safex-pomsky

A grammar-driven Pomsky frontend with a syntax profile (P0a) and a first checked
CPU profile extended through positive ASCII sets (P0c), specified in [SAFEX27](../../../specs/SAFEX27-pomsky-frontend.md).
The CPU profile supports nonempty quoted literals, positive ASCII sets and flat
sequence, Unicode literal data, and explicit
whole-text/start/search scope. It constructs target-independent IR and always
uses the VM's checked constructor. Broader P0 syntax, captures and general
Pomsky compatibility remain separate work. No external compiler runs in this
library, and it has no fallback or backend-specific instructions.

```rust
use safex_pomsky::{parse, SourceLimits, PROFILE};
let ast = parse("'hello'", &SourceLimits::default()).unwrap();
assert_eq!(ast.profile, PROFILE);
assert_eq!(ast.literals[0].value, "hello");
assert_eq!(ast.literals[0].span, 0..7);
```

Single quotes are raw, including backslashes. Double quotes permit only escaped
backslash and double quote; an escaped letter n is refused. Empty and multiline
strings and Unicode literal text can be described by the syntax tree; eventual
matching eligibility is a separate lowering obligation. Outside strings, upstream
whitespace and `#` comments are skipped. Unknown punctuation survives lexing and
full-input parsing refuses it. Outside-profile diagnostics do not judge upstream
validity.

`SourceLimits` bounds source before lexer ownership, lexical pieces (tokens,
trivia and EOF), descriptor capacity, coordinate work, total decoded UTF-8 bytes
and parser depth. Pieces conservatively bound tokens: a comment also consumes
one piece. Default source/literal limits are 64 KiB; source hard ceiling is 1 MiB,
piece hard ceiling 65,536, default pieces 16,384, descriptor ceiling 16 MiB,
coordinate-work ceiling 8 MiB, and parser-depth default 8/ceiling 16. The flat
grammar does not support source nesting. These are logical bounds, not process
memory or allocator-exhaustion guarantees. Static diagnostics carry phase/category,
profile and UTF-8 byte ranges without quoting user input. No host authority is granted.

The inert [companion ledger](fixtures/p0a.json) pins canonical grammar bytes,
upstream source URLs/digests and independently authored values/ranges. It is
separate from the twelve-family Dart/Swift migration fixture corpus. Tests compare
native projections to canonical grammar-tool output, all ASCII literals and
representative Unicode, upstream whitespace, comments/multiline text, limits and
EOF. Owned negative controls corrupt raw decoding, byte ranges or trailing-input
handling; tests must detect each. Further owned controls inject invalid
ordinal/range/token projections and refused literal reservation to test fail-closed
stage handling. They do not replace the shared provider or process allocator. These are finite syntax checks, not official
executable differential matching, task coverage or readability data.

Regenerate with the existing `grammar-tools` application, from the repository
root (using its separately built executable on PATH):

```sh
grammar-tools compile-tokens code/grammars/pomsky/pomsky.tokens -o code/packages/rust/safex-pomsky/src/_tokens.rs
grammar-tools compile-grammar code/grammars/pomsky/pomsky.grammar -o code/packages/rust/safex-pomsky/src/_grammar.rs
cargo test --manifest-path code/packages/rust/Cargo.toml --locked -p safex-pomsky
```

Grammar changes update ledger digests. Tests never rewrite expected output or
invoke upstream processes. Runtime dependencies are existing repository language
crates; their transitive dependencies retain existing policy treatment. No new
dependency exception is granted. This slice does not establish full Pomsky support.

See [qualification scope](QUALIFICATION.md) for executed checks and measured coverage limitations.

## First checked CPU profile

```rust
use safex_pomsky::{compile, Options, Scope};
let pattern = compile("'hello' '🙂'", &Options {
    scope: Scope::Search,
    ..Options::default()
}).unwrap();
assert_eq!(pattern.find("xhello🙂!"), Ok(Some(1..10)));
```

`translate` returns inert public Pattern IR with source spans. `compile` always
calls `CheckedPattern::compile`; malformed IR, core budgets and runtime refusals
retain typed errors. The CPU profile qualifies Boolean and selected-span outputs. Its read-only
`checked()` accessor has the generic VM contract; additional operations are not
claimed to reproduce a Pomsky dialect API. Compilation selects reference CPU
execution; source lowering contains no SIMD/GPU selection.

`Options` supplies independent source, IR-node and VM budgets, plus explicit
`Scope::{WholeText, AtStart, Search}`. The IR-node default is 4,096, hard ceiling
65,536. Scope constrains matching in IR, rather than filtering a completed first
match. Foreign leftmost-first/report-only ambiguity policies stay local to this
frontend; the SafeX language's stricter composition checks are unchanged. Empty
literals and all syntax beyond the admitted literal/positive-ASCII-set sequence
profile are refused.

P0a describes decoded syntax; P0b additionally reproduces the pinned compiler's
per-literal emission behavior. CR emits LF and consumes the next scalar, dropping
it only if LF. Consecutive CRs therefore emit LF then CR; state resets at each
literal boundary. This is not whole-source normalization: bare CR does not end a
comment. Original source spans survive, and the bounded in-place transformation
never grows decoded storage. The VM and SafeX literals retain their own semantics.

Parity tests consume 148 immutable official Rust-flavor compiler outputs plus
five supplementary NUL/CR/comment/boundary observations. Rust regex 1.13.1 and an
independent finite literal model compare spans/Booleans under all three scopes.
The official CLI's own test engine is a different recorded version; its build is
not reproduced. Source/raw-response hashes are checked; observed regex output is
never used by the shipping translator. These fixtures are authored conformance
cases, not an estimate of regex task coverage. CPU resource-prefix tests separately
compare an independently built IR literal, and owned faults exercise scope/order,
budgets, invalid IR, storage refusal and emission mistakes.


## Positive ASCII sets (P0c)

```rust
use safex_pomsky::{compile, Options, Scope};
let pattern = compile("'id:' ['A'-'Z' '0'-'9' '_']", &Options {
    scope: Scope::WholeText,
    ..Options::default()
}).unwrap();
assert_eq!(pattern.find("id:Z"), Ok(Some(0..4)));
assert_eq!(pattern.find("id:é"), Ok(None));
```

The current `MATCH_PROFILE` is `pomsky-v0.12.0-p0c-ascii-set-cpu`. A quoted
class item contributes its ASCII members; a range has one ASCII scalar per
endpoint and requires the first to be strictly less than the second. Both
endpoints are included. Duplicate/overlapping members form a union; sorted,
disjoint, non-touching `Set` IR ranges preserve the full original bracket span.
Empty members, non-ASCII class members, equal/descending ranges, negation,
names/properties, code points, set operators, groups and repetition are refused.
The public syntax-only `parse` API still recognizes only its original P0a grammar.
CPU atoms use a separate canonical grammar pair and generated native projections.

Classes preserve CR, including singleton and duplicate CR. At the pinned source,
`UnicodeSet::try_into_char` explicitly excludes CR; singleton class escaping
therefore bypasses literal newline normalization. The independently frozen raw
membership fixture and official Rust-flavor outputs confirm this distinction.
The initial contrary source hypothesis was corrected before qualification; the
raw observations and independent fixture were never rewritten to fit it.

`Options` additionally bounds written class items, total canonical ranges and
translation work across the entire expression. Item/range defaults are 4,096,
with hard ceilings 65,536; work defaults to 262,144 with hard ceiling 4,194,304.
One work ledger prices CST visits, raw quoted bytes, membership work, candidate
nodes and sequence edges before doing that work. The existing decoded-byte
counter spans every literal and class quote, including duplicate members and
range endpoints. Individually admitted atoms can therefore fail when joined.
The checked VM independently rechecks the complete candidate and its budgets.

The new offline parity test checks 154 separately authored patterns and 69,906
scope/text cells against their frozen membership expectations, retained official
compiler outputs interpreted by the separate Rust regex 1.13.1 reference runner. Those
are the same finite cells across stages, not additive independent examples.
No reference tool runs from the library or Cargo tests. Independent set-model
and separately constructed checked-IR tests also cover UTF-8 spans, runtime
budget results and typed aggregate refusals; owned controls expose wrong unions,
range endpoints, CR rewriting, storage/stage faults and omitted shared limits.
Qualification and evidence bindings are in [ASCII-SET-QUALIFICATION.md](ASCII-SET-QUALIFICATION.md).
The later [merged-parent check record](P0C-RESTACK-QUALIFICATION.md) binds the
unchanged source and historical coverage to its fresh affected-package checks.

## Explicit fixed-width choices (P0d)

```rust
use safex_pomsky::{compile_choices, ChoiceOptions, Scope};
let mut options = ChoiceOptions::default();
options.cpu.scope = Scope::Search;
let pattern = compile_choices("('é' | 'ab')", &options).unwrap();
assert_eq!(pattern.find("λab🙂"), Ok(Some(2..4)));
```

`parse_choices`, `translate_choices` and `compile_choices` select
`pomsky-v0.12.0-p0d-fixed-width-choice-cpu`. Plain grouped sequences and recursive
parenthesized choices retain original UTF-8 source ranges. All arms at every
nested choice must have equal positive **byte widths**; scalar counts may differ.
The earlier `parse`, `translate`, `compile`, `Options` defaults and refusals stay
unchanged. The new `ChoiceSyntax` is inert data; executable `ChoicePattern`
construction always enters the checked VM with the caller's VM limits.

The new profile refuses CR in decoded literal/class data, including the interior
of a range. Comments and trivia keep their existing lexer behavior. Legacy
literal emission and class CR behavior remain as specified above. Bare choices,
empty arms/literals, variable-width choices, captures, names and repetition are
outside this explicit profile.

`ChoiceOptions.cpu` retains the source/class/work/IR-node/VM controls. Its choice
defaults use shared parser rule depth 128; the hard ceiling is also 128.
`ChoiceOptions.limits` separately bounds group depth (default 8, hard 16), arms
per choice (16), total arm edges (256, hard 4,096), semantic nodes (4,096, hard
65,536), semantic logical storage and candidate IR logical storage (each 1 MiB,
hard 16 MiB). Tokens are guarded before recursive parsing. One ledger covers all
branches, groups, classes and joins. Semantic child slots are priced/reserved
before filling, and candidate node/edge/data storage is admitted before arena
allocation. Earlier source/CST ownership has its own bounds; these logical
ledgers do not measure allocator overhead or RSS.

Only Boolean and selected full-span behavior is qualified. Structural group
wrappers can affect VM optimization eligibility and program/workspace costs,
so semantically equivalent IR need not have equal Usage. Exact resource-prefix
controls use independently authored fixed IR shapes, retaining every core
budget and typed refusal. The new profile does not alter SafeX source or snippet
composition checks. The common reference fixtures are finite, independently
frozen upstream/model observations; source rewriting, external execution and
fallback are absent from this library.

Exact source, reference, resource-control and source-line bindings are in
[FIXED-WIDTH-CHOICE-QUALIFICATION.md](FIXED-WIDTH-CHOICE-QUALIFICATION.md).
The [merged-parent qualification](P0D-RESTACK-QUALIFICATION.md) records fresh
affected-package checks with the source, fixtures and historical coverage preserved.

## Positive exact-count ASCII literals

The separate, opt-in `pomsky-v0.12.0-exact-ascii` profile provides
`parse_exact_literal`, `translate_exact_literal` and `compile_exact_literal`,
with `ExactLiteralOptions` and independent `ExactLiteralLimits`. Existing
profiles, entry points, defaults and refusals above are unchanged.

```rust
use safex_pomsky::{compile_exact_literal, ExactLiteralOptions};
let pattern = compile_exact_literal("'ab'{3}", &ExactLiteralOptions::default()).unwrap();
assert_eq!(pattern.find("ababab"), Ok(Some(0..6)));
assert_eq!(pattern.find("abab"), Ok(None));
```

The entire source is one nonempty quoted printable-ASCII literal followed by
one canonical decimal count `{N}`, with N from 1 through 256. For example,
`'ab'{2}` describes repetition of the whole body, `abab`. Single quotes are
raw: backslashes stay literal. Double quotes are cooked and permit only escaped
double quote and escaped backslash. SPACE, TAB, CR and LF may occur between
or around tokens; comments and other trivia are refused. Decoded control or
non-ASCII data, zero/leading-zero counts, ranges, stacked repetition, groups,
choices, classes and captures are outside this initial profile.

Source, lexical pieces/descriptors, pre-CST work, parser depth, CST visits,
decoding work, semantic nodes/storage, count/product, lowering work and IR
nodes/storage have separate admission checks. Decoding charges source-byte
reads and decoded-byte copies in one pass; it does not reserve raw width while
claiming decoded-width storage. Lowering admits all remaining candidate work
and logical storage before IR reservations. Logical bytes are not allocator
capacity or RSS guarantees. Syntax and translation remain inert data;
`compile_exact_literal` always enters the normal `CheckedPattern` constructor
with the complete Literal-plus-Repeat IR and caller VM limits. No fragment
certificate bypasses whole-candidate checks. Scope is explicit, defaulting to
WholeText, and preserves the existing AtStart/Search meanings.

The checked core retains its capture, repetition-placement and joined-snippet
safety checks. This profile adds no capture syntax, snippet-text adapter,
loader, external fallback, target hint, SIMD or new executor selection. Broader
operations reached through the immutable checked-pattern getter retain their
core contract; no additional dialect parity is claimed.

In an otherwise well-formed source, a count of zero is refused as
`UnsupportedSemantics`, a leading zero as `Syntax`, and a count above the limit
as `AnalysisLimit`. In a source the parser rejects, such a count is `Syntax` only
when it directly follows a `{` that is the first token or follows a quoted
literal; otherwise the refusal is `NotImplemented`, as for `U+0041`, `::0`,
`.{300}` or `x{1000}`. Unterminated quotes are `Syntax`. Unbalanced or nested braces
are `Syntax` within the five-token ceiling (four terminals plus end of input)
and when no second count is met first; otherwise they are `NotImplemented`.

Retained official observations cover 48 sources, 84 child invocations, 282 text
observations and 846 scope cells. Of those sources, 36 are eligible here and 12
are deliberately excluded; the official compiler accepted 43 and refused five.
Upstream acceptance does not widen this profile. Package tests run every source
and cell through this frontend. Commands, counts, coverage and limits are in
[EXACT-COUNT-QUALIFICATION.md](EXACT-COUNT-QUALIFICATION.md). No performance
result is claimed.

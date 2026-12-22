# SAFEX13: Rust checked-compile diagnostics

## Status and scope

This contract extends the first Rust checked-compiler step in
[`SAFEX00-checked-pattern-language.md`](SAFEX00-checked-pattern-language.md).
It defines stable diagnostics for checked compilation only. It does not qualify
matching, establish all-input language conformance, or change the legacy
`Regex` parser's compatibility behavior.

Checked compilation also validates its emitted private VM program before
constructing `CheckedPattern`, as specified by
[`SAFEX18`](SAFEX18-rust-emitted-program-validation.md). That validator may
return the additional internal category below; it does not reinterpret valid
source as malformed.

## Public result shape

`CompileError` keeps its typed category (`InvalidPattern`, `Unsupported`,
`ResourceLimitExceeded`, or `CompilerInvariant`) and carries a stable
`DiagnosticId` plus an optional `SourceSpan`. A span is a half-open UTF-8 byte
interval into the exact source passed to `CheckedPattern::compile`. Syntax and unsupported-construct errors
must carry a span. A resource error caused only by a global configured ceiling
may carry no span; a source-local resource error should carry the triggering
source span when that location is known without additional scanning.

The compiler must assign metadata at the detection site. It must not recover a
position or category by parsing `Display` text, feature labels, or another
human-readable message. Diagnostics contain a short explanation and do not
include source contents by default. `InvalidPattern`, `Unsupported`, and
`ResourceLimitExceeded` remain distinct and are never converted into no-match.
The checked AST parser is the syntax authority and returns typed internal
failure data containing category, stable ID, and character-index span. The
checked decoder records UTF-8 byte offsets while building its bounded scalar
buffer, then translates the parser span without rescanning source after a
failure. The compatibility parser keeps its existing error/API behavior.

No diagnostic construction may add an unmetered source scan or unbounded
allocation. Any span-offset table or diagnostic-owned data must fit the
existing checked source/work/storage accounting; static diagnostic IDs and
bounded messages are preferred. For the checked parser's scalar buffer of
`S` Unicode scalar values, the UTF-8 offset table reserves `S + 1` `usize`
slots, including the terminal `source.len()` sentinel. The compile storage
envelope charges `S * size_of::<char>() + (S + 1) * size_of::<usize>()` before
either vector is allocated, and preprocessing work is precharged from the
source byte ceiling before counting scalars.

## ID mapping

The stable mapping follows the closed catalog in SAFEX00:

| Diagnostic ID | Cause / category |
|---|---|
| `SFX-REJ-001` | Backreference syntax; `Unsupported` |
| `SFX-REJ-002` | Lookaround syntax; `Unsupported` |
| `SFX-REJ-003` | Recursive/subroutine, conditional, embedded-code, atomic, or possessive syntax; `Unsupported` |
| `SFX-REJ-004` | Unknown escape, shorthand/property class, word boundary, inline flag, or other excluded construct; `Unsupported` |
| `SFX-REJ-005` | Malformed or descending class range, malformed brace form, or invalid bound; `InvalidPattern` |
| `SFX-SRC-001` | Other malformed source structure, such as unmatched group delimiter; `InvalidPattern` |
| `SFX-LIM-001` | Source byte ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-002` | Parse steps, AST nodes, or nesting ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-003` | Mandatory minimum or finite maximum repetition ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-004` | Compile steps, instruction count, program storage ceiling, or refusal of checked limit configurations above implementation hard caps; `ResourceLimitExceeded` |
| `SFX-INT-001` | Emitted checked program violates a private structural invariant; `CompilerInvariant` |

The IDs for accepted constructs in SAFEX00 identify language constructs, not
errors. A successful compile has no diagnostic ID. Checked compilation uses
the rejection/resource IDs above and the emitted-program internal ID
`SFX-INT-001`; runtime IDs (`SFX-LIM-005` and `SFX-LIM-006`) belong to the
separately metered execution API.
An unsupported checked limit configuration is rejected before source
inspection, maps to `SFX-LIM-004`, and has no source span because no source
token caused the refusal.

`CompilerInvariant` has no source span and owns no allocated message text.
Its display uses fixed text. It is distinct from `InvalidPattern`,
`Unsupported`, and `ResourceLimitExceeded`, and callers must not convert it to
`NoMatch` or retry a legacy engine. Adding this enum variant requires downstream
exhaustive matches to handle the new category. The public error need not expose
which individual private check failed.

Within rejected forms, every ASCII digit escape `\0` through `\9` is
`SFX-REJ-001`. This includes `\0`, which is not a numeric backreference but
is still rejected by the ASCII-digit escape rule and SAFEX00's closed escape
grammar. A literal U+0000 source scalar is distinct from the two-scalar escape
spelling backslash-plus-zero. Lookaround prefixes are `SFX-REJ-002`; recursion,
subroutine, conditional, embedded-code, atomic, and possessive forms are
`SFX-REJ-003`; unsupported escapes/classes, flags, and lazy suffixes are
`SFX-REJ-004`.

## Deterministic recognition and precedence

The following clauses are normative expected-answer rules. They resolve cases
not uniquely determined by the older wording; they are not claims about what
the current parser returns. After the admission phases below, syntax and
unsupported constructs report the earliest grammar failure reached left to
right. Unsupported forms span the complete recognized discriminator, not later
body text. A bare `(` is an ordinary group opener; `(?` enters group-extension
classification.

| Prefix or form | Result | Scalar span |
|---|---|---|
| `(?:` | accepted noncapturing group | none |
| `(?=` or `(?!` | Unsupported / REJ-002 | 3 scalars |
| `(?<=` or `(?<!` | Unsupported / REJ-002 | 4 scalars |
| `(?P=` | Unsupported / REJ-001 | 4 scalars |
| `(?R`, `(?0` through `(?9`, `(?>`, `(?(`, `(?{`, `(?&` | Unsupported / REJ-003 | shortest listed discriminator |
| `(?P>` | Unsupported / REJ-003 | 4 scalars |
| any other `(?` extension | Unsupported / REJ-004 | `(?` and first following scalar, if present; otherwise available prefix |

Specific prefixes take priority as soon as their discriminator is present:
`(?<` is REJ-004 until extended to `(?<=` or `(?<!`; `(?P=` is REJ-001;
`(?P>` is REJ-003; `(?R` and `(?1` are REJ-003. `(?P` at EOF is REJ-004.
Unknown/partial prefixes use the available discriminator extent. Outside group
prefixes, `\0` through `\9` span slash plus one digit and map to REJ-001;
`\k<` spans those three scalars even when its name or closing `>` is absent.
`\p`/`\P`, shorthand classes, word boundaries, and other excluded escapes
map to REJ-004 over slash plus following escape letter. Lazy `?` suffix after
a valid greedy quantifier maps to REJ-004 at that suffix; possessive `+` maps
to REJ-003 there. A repeated quantifier not recognized as one of these suffixes
is SRC-001 at the second quantifier.

For malformed spans, an unmatched closing `)` is that scalar. At EOF, an
unmatched group reports the innermost still-open `(` scalar: `((` and `((a`
report the second opener. An unclosed class reports its opening `[`. Empty `[]`
and `[^]` report the closing `]`. A leading unescaped class hyphen reports that
hyphen. A hyphen immediately before class `]` or EOF is a trailing hyphen and
reports that scalar as REJ-005, taking priority over a missing endpoint and an
unclosed-class fallback. Class range validation follows lexical classification
of the right endpoint. A supported class escape that cannot be a range endpoint
(e.g. `\-`, `\]`) makes the full attempted range REJ-005. An unsupported
class escape at the endpoint (e.g. `\q`) is REJ-004 over its two escape
scalars and takes priority over the enclosing range. A trailing escape at EOF
is SRC-001 at its slash. A descending raw range spans both endpoints and `-`.
Other invalid/missing range endpoints span left endpoint through the last
consumed range scalar, excluding a closing `]`.

A repetition attempt starts at `{` and ends at the first subsequent raw U+007D
`}` inclusive, or at EOF if absent. `{}` and all malformed/overflowing or
reversed bounds span that entire token. A valid configured max-repeat overrun
is LIM-003 over the same full brace token. For boundary identification, each
scalar inspected after `{`, including the first `}`, is charged one unit from
the existing parser-work budget before inspection. Any extra inspection or
rescan needed to establish this boundary must be charged against that same
existing budget; no unmetered diagnostic-only traversal or new algorithm is
introduced. If work cannot be paid, LIM-002/None wins before the malformed-bound
answer. Examples: `{3x}b` spans `{3x}`; `{3x` spans through EOF.

## Admission and simultaneous-failure order

1. Reject caller limits above hard caps before source inspection: LIM-004,
   no span.
2. Check original UTF-8 byte length: over-limit is LIM-001, no span.
3. Reserve the fixed preprocessing-work charge from source bytes: overflow or
   insufficient work is LIM-002, no span.
4. Admit bounded scalar/offset workspace and preprocessing storage; global
   arithmetic/storage refusal is LIM-004, no span.
5. Check AST upper-bound arithmetic (overflow is LIM-002, no span), then source
   preflights in order: nesting, then capture groups. Each reports its first
   excess opener as LIM-002. If both exceed, nesting wins. These source-local
   errors precede later static-storage admission.
6. Admit class-range/static program storage before parser or AST growth;
   arithmetic/ceiling refusal is LIM-004, no span.
7. Parse left-to-right, paying required parser-work charge before inspecting
   each next source unit and AST-node charge before growth. Global exhaustion is
   LIM-002/None and precedes the syntax outcome requiring the unpaid operation.
   The first reached syntax/unsupported error wins otherwise. Parser nesting is
   LIM-002 at its excess `(`; valid over-limit repetition is LIM-003 over its
   brace token.
8. After parse, enforce weighted/static emitted-program storage; refusal is
   LIM-004/None.
9. Before emission, calculate instruction requirement, compiler-work
   requirement, and range-summary charge. Arithmetic, visit-budget, or
   configured excess is LIM-004/None; checks precede emitter traversal.
10. Unexpected emitter rejection or checked-program validation failure is
    internal CompilerInvariant/SFX-INT-001/None, not a source diagnostic.

Global resource/admission errors have no span. Source-local ceilings report
 their triggering source scalar/token as specified. The source-byte ceiling is
always LIM-001/None, including when its byte limit falls inside a UTF-8 scalar.
If later exact controls show the implementation differs from this ordering,
stop exact-diagnostic work and report the mismatch; do not change expected
answers to fit production. No allocator failure, RSS, or OS memory claim is
made here.

## Examples and coverage boundary

| Source / configuration | Expected category / ID | Span |
|---|---|---|
| `\0` | Unsupported / REJ-001 | scalar `[0,2)` |
| `(?P=name)` | Unsupported / REJ-001 | scalar `[0,4)` |
| `\k<name>` | Unsupported / REJ-001 | scalar `[0,3)` |
| `((a` | InvalidPattern / SRC-001 | scalar `[1,2)` |
| `[a-]` | InvalidPattern / REJ-005 | scalar `[2,3)` |
| `[a-\q]` | Unsupported / REJ-004 | scalar `[3,5)` |
| `a{3x}b` | InvalidPattern / REJ-005 | scalar `[1,5)` |
| `é\q` | Unsupported / REJ-004 | UTF-8 bytes `[2,4)` |
| `abc`, max source bytes 2 | ResourceLimitExceeded / LIM-001 | none |

These are normative examples, not observations of current production behavior.
The all-identity diagnostic corpus is not established by this contract. Any
future exact fixture must report its actual finite count, skips and eligibility
rules, and be labelled partial/open unless an independently derived ledger
classifies every selected identity. Preserve the existing fixed source/test
pins and metrics unless a reviewed CI recipe amendment changes them. The
existing pinned examples remain representative checks; they do not establish
all-input conformance or source-to-WIR semantic equivalence. SFX-INT-001 stays
internal-only and has no source positive case. Known compatibility deviations,
including the current named-backreference scan potentially spanning through
`>` rather than the normative minimal `\k<` discriminator, are stop/report
gates for later exact tests and separate production review, not reasons to
rewrite expected answers.

## Required tests and evidence boundary

Future tests pin IDs and byte spans for the cases above, multibyte input,
malformed bounds/classes, work exhaustion, and source-local resource errors.
They must check typed category, ID and optional span without parsing display
text; a finite curated fixture must disclose its scope and zero-skip/count
invariants. These tests are source-level diagnostic checks, not exhaustive
language or all-input proof. This document change alone adds no tests and
claims no test/build result.

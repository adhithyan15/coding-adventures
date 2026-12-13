# SafeX independent source-language oracle

## Purpose and limits

This specification adds the source-grammar validation layer called for by
[SAFEX00 §Language validation evidence](SAFEX00-checked-pattern-language.md#language-validation-evidence)
and tracked by issue #21153. It defines an independent recognizer and a finite
source domain. It does not claim to prove every SafeX source, all Unicode, or
all matcher behavior. The bounded token enumeration is exhaustive only over
the fixed 65,641 source values derived from this fixture.

The recognizer is test-only and independent of the production scanner, parser,
AST, compiler, Pike VM, and host regular-expression packages. It implements
the accepted and rejected syntax in SAFEX00 directly. It must not call or
reimplement production pre-scan helpers as its oracle. A disagreement is useful
regardless of which side is wrong; changes to SAFEX00 must review both the
fixture and this recognizer.

## Normative grammar decisions

The recognizer follows SAFEX00's EBNF and prose literally:

- `class_escape` is a standalone `class_item`. It is not a `class_scalar` and
  cannot serve as a range endpoint. Thus `[\\-]` is an accepted one-item
  class, while `[\\--a]` is invalid: the escaped hyphen is a complete item,
  and the following raw hyphen cannot start a range.
- `class_scalar` permits raw `[` and permits raw `^` except as the first class
  item after `[`. Therefore `[[a]` and `[a^]` are accepted. Literal `]`, `\\`,
  `-`, and an initial `^` require the explicit class escapes or negation form
  stated by SAFEX00. No new `\\[` escape is introduced.
- Backslashes are ordinary source scalar values unless paired by one of the
  exact escape forms in SAFEX00. This token domain has no dangling single
  backslash; a trailing-backslash case belongs to the separate positive and
  negative construct corpus.

These rules do not infer syntax from the legacy Rust parser. They preserve the
published SafeX grammar and make the finite source oracle's interpretation
explicit.

## Machine-readable token fixture

`fixtures/safex-v0/source_tokens.json` is the authoritative token domain. Each
token has a stable `TOK-nnn` ID and an explicit sequence of Unicode scalar
codepoints. Codepoints are concatenated exactly to make a source string. This
makes LF, U+0301, and backslashes unambiguous independently of Markdown or JSON
string escaping. In particular, TOK-021 is the SafeX source token containing
two literal U+005C scalars; shorthand and backreference tokens each carry their
own one-U+005C prefix. The fixture states the profile/version and expected
counts.

Enumerate every token-ID sequence of lengths zero through three in a fixed
order. There are `1 + 40 + 40^2 + 40^3 = 65,641` sequence attempts. For this
exact fixture there are also 65,641 distinct concatenated source strings; the
test derives and asserts this value rather than treating it as an assumption.
It records sequence attempts and unique source strings separately. If a later
fixture version has aliases, every sequence identity is still checked while
production compilation may be deduplicated by source value only if the test
preserves the mapping back to all sequence identities.

This finite domain does not contain every Unicode scalar, every escape, or
arbitrarily long source. It intentionally includes ordinary literals, LF,
composed/decomposed Unicode representatives, grammar punctuation, valid and
invalid group/flag forms, shorthands/properties, backreferences, lookaround
prefixes, and malformed token boundaries.

A separate contextual positive corpus supplies source strings absent from the
fixed token alphabet. For every escaped-metacharacter literal in SAFEX00's
`escaped_metacharacter` set, append each supported greedy quantifier: `?`, `*`,
`+`, `{0}`, `{0,1}`, and `{0,}`. Construct the source from explicit scalar
values rather than concatenating the human-readable Markdown spellings. Each
case must be accepted and checked against the denotation of zero, one, or two
copies of that literal as appropriate. This corpus catches a source scanner
that mistakes a quantifier after an escaped metacharacter for a lazy or
possessive suffix. It is reported separately from the T^0..T^3 sequence and
unique-source counts.

A directed mutation corpus uses codepoint arrays as the canonical spelling of
each source. Its accepted bases are `(a)` `[40,97,41]`, `(?:a)`
`[40,63,58,97,41]`, exact repetition `a{1}` `[97,123,49,125]`, escaped
literal `\.` `[92,46]`, and escaped class singleton `[\-]`
`[91,92,45,93]`. It deletes/inserts group delimiters (`(a` `[40,97]`, `a)`
`[97,41]`, `(?:a` `[40,63,58,97]`), deletes/inserts repetition delimiters
(`a{1` `[97,123,49]`, `a{1}}` `[97,123,49,125,125]`), and substitutes the
escaped character (`\q` `[92,113]`, `[\q]` `[91,92,113,93]`). Expected
independent classifications are `InvalidSyntax` for delimiter edits,
`UnsupportedConstruct` for unknown escapes, and `Accepted` for each base. It
also pins lazy and possessive suffixes `a{1}?` `[97,123,49,125,63]` and
`a{1}+` `[97,123,49,125,43]` as `UnsupportedConstruct`.

When a source contains more than one possible failure, classification uses
left-to-right parser-first precedence after resource preflight: the recognizer
returns the first failure encountered and does not scan ahead for a later
excluded feature. Thus `)(?=a` is `InvalidSyntax` at the stray closing group,
while `(?=a` is `UnsupportedConstruct` at the lookaround opener. The first
source is `)(?=a` `[41,40,63,61,97]`; the second is `(?=a`
`[40,63,61,97]`. These codepoint arrays are authoritative. A one-scalar
trailing-backslash source `[92]` is separately classified as `InvalidSyntax`. A configured
resource preflight may refuse a source before parsing and is recorded as a
resource outcome, never as syntax. The production comparison must honor this
specified category precedence; a scan-ahead-only mismatch is a real failure.

## Independent recognizer and resource limits

The recognizer returns one of `Accepted(independent_ast)`,
`Rejected(UnsupportedConstruct)`, `Rejected(InvalidSyntax)`, or
`RecognizerLimitExceeded(resource)`. Its AST is a test-only representation
with no production types. The implementation uses a fuel-counted derivation
algorithm with an explicit maximum grammar nesting depth. Recursion depth is
checked before entering a nested group. Its fixed ceilings are 24 source
bytes, 256 parser steps, 64 AST nodes, and nesting depth 8. The byte check runs
before collecting scalars; it also bounds the scalar vector to at most 24
entries, so there is no independent scalar limit or proportional pre-check
allocation. All counters use checked arithmetic. Exhausting any
recognizer ceiling is a distinct test failure, never an invalid-pattern
classification or a skipped case.

For each source value, compare recognizer membership and rejection category
to the public checked compiler result. Successful independent parses must
compile. A production `Unsupported` or syntax error is compared to the matching
independent rejection class. A typed production resource error is recorded as
`ValidButResourceLimited` when the independent recognizer accepted the source;
it is not counted as a grammar rejection. The current fixture is small enough
that the default limits should admit every accepted source; any such outcome
must be counted and surfaced, and the test gate fails unless a separately
specified expectation justifies it.

Where the independent AST belongs to the already specified semantic-model
subset in [SAFEX05](SAFEX05-rust-language-evidence.md), compare compiled
`FullMatch` and `Search` behavior to that independent denotation on the
corresponding bounded inputs. For other accepted AST forms, source acceptance
is checked here and semantic coverage remains in the construct corpus or a
later bounded-model revision. The production checked API does not expose a
normalized production AST; this test does not add an internal shortcut or claim
AST identity evidence.

## Corpus and mutations

The separate SAFEX05 construct corpus remains required for every accepted and
rejected construct ID, including malformed source not represented by the
finite token alphabet. Add at least one positive and one negative case for the
class distinctions above. Mutations of accepted fixtures must include
standalone escaped class items turned into invalid range syntax, raw class
`[`/noninitial `^` retained as valid, deletion/insertion of grouping and
quantifier delimiters, and escape-character substitutions. A mutation is
useful only when it preserves the intended surrounding source and has a
specific independent expected classification.

## Evidence reporting and gate

Record the fixture ID, recognizer profile, source-attempt count, unique-source
count, accepted count, each rejection category count, valid-but-resource-limited
count, recognizer-limit count, and public-compiler comparison count from the
actual run. Do not hand-write outcome counts as if they were execution receipts.
The gate requires zero recognizer-limit outcomes and agreement for all
65,641 sequence identities. Any normalized-semantic comparisons have their
own actual count. This establishes only bounded source-language agreement on
the fixture domain. It does not establish arbitrary-source parser correctness,
full Unicode coverage, the semantic model's full-domain correctness, or
SafeX security certification.

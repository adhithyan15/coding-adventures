# regex-engine — zero-dependency, linear-time regex (`is_match` core)

## Checked SafeX compile and boolean execution

The additive `regex_engine::checked` module exposes a separate typed path:
`CheckedPattern::compile(source, CompileLimits::default())`, followed by
`CheckedPattern::is_match(text, mode, limits) -> Result<bool, MatchError>`.
The checked v0 grammar is case-sensitive and accepts scalar literals, explicit
scalar-range classes, grouping, alternation, greedy repetition, dot, and
`^`/`$`. It rejects shorthand classes, Unicode properties, word boundaries,
inline flags, lazy quantifiers, lookaround, backreferences, and unknown escapes.
Invalid syntax, unsupported syntax, and exhausted compile or runtime budgets
remain distinct typed errors.
Compile errors expose a stable `DiagnosticId` through `diagnostic_id()` and an
optional half-open UTF-8 byte `SourceSpan` through `source_span()`. Source syntax
and unsupported-construct errors identify their source bytes; global configured
resource ceilings can have no span. `ResourceLimitExceeded` stays distinct from
invalid syntax and from a completed `Ok(false)` match. The diagnostic catalog,
ID mapping, and span rules are specified in
[SAFEX13](../../specs/SAFEX13-rust-compile-diagnostics.md).

Boolean execution exposes `MatchMode::FullMatch` and `MatchMode::Search`. The
runtime checks UTF-8 input bytes before decoding, uses an independent scalar
decode budget and VM work budget, bounds live threads and VM workspace, and
returns `Ok(false)` only after a completed no-match. Its borrowed `&str` path
does not build a second input string, character vector, or offset vector. The
`MatchLimits::default()` profile is finite; callers may choose smaller limits.
The decoded-storage budget is currently unused for this borrowed-input API.

This slice does not qualify captures, match extents, iteration, or replacement.
It makes no exhaustive-language or cross-language safety claim. The pre-existing
`Regex` and `RegexBuilder` APIs remain the compatibility profile and are not
covered by the checked boundary.

A from-scratch regular-expression engine covering the subset the Engram
flashcard search needs, built so the Engram stack needs no third-party regex
crate (zero-dependency policy). This first release ships the **`is_match`**
(boolean) core.

## Why a Pike VM

Engram runs **user-supplied** `re:` search patterns. A recursive-backtracking
matcher can take *exponential* time on adversarial patterns (e.g. `(a*)*b`) — a
denial-of-service. This engine compiles to bytecode and runs a **Pike VM**
(Thompson NFA simulation): it advances all possible matches in lockstep, so
matching is always **O(pattern × input)**, never exponential.

## Where it sits in the stack

Engram's search uses regex in three boolean ways — user `re:` patterns,
whole-word matching, and `*`/`_` glob matching — all of which are `is_match`.
Those are the target of this crate. (The one place Engram needs a match *extent*,
the media-tag `replace_all`, keeps using the `regex` crate until a later,
separately-verified change adds extents here.)

## Supported syntax

Literals; `.`; `\d \D \w \W \s \S`; `\n \r \t \f \v \0`; escaped ASCII
punctuation; the Unicode property classes `\p{Alphabetic}`, `\p{Mark}`,
`\p{Nd}` (and `\P{…}`); `[...]`/`[^...]` with ranges, where the shorthand and
property escapes (negated ones included) add their set to the class;
`(...)`/`(?:...)`; `|`; `* + ?` and `{m}`/`{m,}`/`{m,n}` (greedy or lazy);
`^ $ \A \z`; `\b \B`; code-point escapes (below); flag groups (below).

### Anchors and `(?m)`

| Anchor | Without `(?m)` | Under `(?m)` |
| --- | --- | --- |
| `^` | start of text | start of text, or right after a `\n` |
| `$` | very end of text | end of text, or right before a `\n` |
| `\A` | start of text | start of text |
| `\z` | very end of text | very end of text |

As in the `regex` crate, only `\n` ends a line (there is no CRLF mode), and
plain `$` does not match before a trailing `\n`.

```rust
use regex_engine::Regex;

let keys = Regex::new(r"(?m)^\w+:$").unwrap();
let found: Vec<_> = keys.find_iter("a:\n  b:\nc:\n").map(|m| m.as_str()).collect();
assert_eq!(found, ["a:", "c:"]);
```

### Flag groups

`(?i)`, `(?m)` and `(?s)` apply from where they appear to the end of the
enclosing group; `(?i:…)` applies inside its parentheses only; `-` turns a flag
off (`(?-m)`, `(?i-m:…)`). Inline flags override the builder's. `u`, `U` and
`x` are accepted only in a `(?…)` at the very start of the pattern (`(?-u)`
selects ASCII classes; `U` and `x` have no effect); elsewhere they are compile
errors.

A code-point escape works inside and outside classes, including as a range
endpoint (`[\x00-\x1F]`), and case-folds under `(?i)`:

| Form | Hex digits |
| --- | --- |
| `\xNN` | exactly 2 |
| `\uNNNN` | exactly 4 |
| `\UNNNNNNNN` | exactly 8 |
| `\x{…}`, `\u{…}`, `\U{…}` | 1 to 8 |

Surrogates, values above U+10FFFF, and malformed forms are compile errors, as
is `\x80`–`\xFF` under `(?-u)`. The `checked` profile accepts none of these.

Any other escape is a compile error. That covers unknown ones (`\q`),
backreferences (`\1`), escapes the `regex` crate has and this engine does not
(`\a \< \>`), non-ASCII characters, and `\b \B \0` inside a
class. `\0` outside a class is NUL, which the `regex` crate rejects.

Character classes and `\b` are **Unicode-aware by default** (matching `regex`);
`(?-u)` selects the ASCII sets. `(?i)` uses Unicode simple case folding.

## Compile limits

`re:` patterns are typed by users, so `Regex`/`RegexBuilder` compile under
fixed ceilings. Exceeding one is an `Error`, never a truncated pattern.

| Limit | Value |
| --- | --- |
| Pattern length | 65,536 bytes of UTF-8 |
| Compiled instructions | 200,000 |
| Character-class ranges held by the parsed pattern | 4,194,304 (32 MiB) |
| Capture groups | 1,000 |
| Repetition bound | 100,000 |
| Group nesting | 250 |

A repeated class shares one range table between all its copies, so
`\p{Alphabetic}{100000}` compiles in about 6 MB. The range limit counts each
class atom written in the pattern, once: `\w{100000}` is one table, while
several thousand `\w` written out reach the limit. The worst accepted patterns
tested stay under 96 MiB of heap while compiling
(`tests/compile_memory.rs`).

Compile time is bounded by the same limits. Each repeated body is compiled once
and its instructions are then duplicated, so compiling reads every part of the
pattern once. A repetition of something that compiles to nothing, such as
`(?:(?:){100000}){100000}`, finishes immediately, and one of an assertion, such
as `(?:\b){100000}`, writes one instruction per copy and stops at the
instruction limit (`tests/compile_time.rs`).

The `checked` profile has its own caller-supplied limits.

## Match limits

The compile limits bound the program, not the matching. A search does up to
(program size x text length) work: linear in the text, never exponential, and
still enormous for a pattern such as `(?:a?){60000}b`, whose 180,000
instructions are nearly all busy on a run of `a`s. When the pattern or the text
is untrusted, use the `try_` methods.

| Method | Stops with `MatchBudgetExceeded` |
| --- | --- |
| `try_is_match`, `try_find`, `try_captures` | after the regex's match limit |
| `try_find_iter` | one limit for the whole iteration; yields one `Err`, then ends |
| `try_is_match_with` | when the caller's shared `MatchBudget` is spent |
| `is_match`, `find`, `captures`, `find_iter`, `captures_iter`, `replace_all` | never |

The limit is set with `RegexBuilder::match_limit` and is 100,000,000
(`DEFAULT_MATCH_LIMIT`) if unset: on the order of a second. A limit of 0 refuses
everything; there is no "unlimited" value. An error says nothing about whether
the text matches.

A **work unit** is:

| Work | Units |
| --- | --- |
| one thread visiting one instruction at one position | 1 |
| starting a search, per compiled instruction | 1 |
| starting a search, per byte of text | 1 |
| copying one capture slot when threads' groups diverge | 4 |

`captures_iter` and `replace_all` have no budgeted form. `program_size` and
`class_range_count` report how large a compiled pattern is, so that a caller
compiling many of them can bound their memory together.

`cat` costs a few units per character. The slot charge is what bounds
`try_captures` on patterns with many groups, in memory too (under four bytes of
slot vectors per unit of limit). A charge is taken after each thread is
followed, so a run can overshoot by at most two visits per instruction.

```rust
use regex_engine::{MatchBudget, Regex, RegexBuilder};

let re = RegexBuilder::new("(?:a?){1000}b").match_limit(100_000).build().unwrap();
assert!(re.try_is_match(&"a".repeat(1000)).is_err());

// One budget for a search over many documents.
let re = Regex::new("fox").unwrap();
let mut budget = MatchBudget::new(1_000_000);
for document in ["the fox", "the dog"] {
    let _found: bool = re.try_is_match_with(document, &mut budget).unwrap();
}
```

`find_iter`, `captures_iter` and `replace_all` are **one pass** over the text,
whatever the pattern: the next match is searched for while the current one can
still grow, and discarded if it does. `a*b|a` on 20,000 `a`s used to rescan the
rest of the text after every match and took over ten seconds; it now takes
milliseconds.

## Match extents

`is_match` (boolean), `find` (the overall match extent), `captures` (per-group
boundaries), the match iterators (`find_iter`/`captures_iter`), and `replace_all`
are all implemented — the full surface Engram's search and media-tag replacement
need. `find`
resolves ambiguity leftmost-first with greedy quantifiers preferring more — the
`regex` crate's default — and reports **byte** offsets.

Getting extents right for **nullable loops** (a quantified body that can match
empty, e.g. `(a?)*`, `(a??)+`, `(a*)*`) is the subtle part: the star of a nullable
body compiles to an "optional-plus" shape whose empty iteration routes to the loop
exit at the correct priority.

`find` is verified against the `regex` crate by its **defining properties**, not a
byte-identical span — because on adversarial patterns the `regex` crate's own
unanchored `find` returns results its *anchored* matcher contradicts (it can skip
the genuine leftmost match), making its `find` the wrong oracle. Using its anchored
matcher as an independent oracle, 40k+ random cases (greedy *and* lazy quantifiers,
alternation, nested groups, nullable loops; multibyte inputs) confirm every
reported span is a **valid** match at the **leftmost** start. The exact greedy
extents — including the nullable-loop fixes — are pinned by hand-verified unit
tests.

The *reported extent* can still differ from the `regex` crate on some adversarial
patterns, chiefly around **lazy** quantifiers and **overlapping greedy
alternation** (e.g. `.+c+|.+.+`, where `regex` reports `0..6` though the first
branch matches `0..3`): the `regex` crate resolves those ambiguities via its NFA's
specific thread priority, which differs from textbook leftmost-first. **`is_match`
stays exact** regardless (separately cross-checked over 35k+ pairs). Real search
patterns — including Engram's only extent consumer, the media-tag regex (disjoint
alternation, greedy throughout) — are unaffected.

## Usage

```rust
use regex_engine::{escape, Regex, RegexBuilder};

assert!(Regex::new(r"\bcat\b").unwrap().is_match("the cat sat"));
let ci = RegexBuilder::new("hello").case_insensitive(true).build().unwrap();
assert!(ci.is_match("HELLO"));

// `find` reports the leftmost match's byte extent and substring.
let m = Regex::new(r"\d+").unwrap().find("abc123def").unwrap();
assert_eq!((m.start(), m.end(), m.as_str()), (3, 6, "123"));

// `captures` reports each group; get(0) is the whole match, get(i) the i-th group.
let caps = Regex::new(r"(\d+)-(\d+)").unwrap().captures("12-345").unwrap();
assert_eq!(caps.get(1).unwrap().as_str(), "12");
assert_eq!(caps.get(2).unwrap().as_str(), "345");

// `replace_all` takes a closure (given each match's captures) or a `$N` string.
let re = Regex::new(r"(\w+)@(\w+)").unwrap();
assert_eq!(re.replace_all("a@b c@d", "$2.$1"), "b.a d.c");
assert_eq!(
    re.replace_all("a@b", |c: &regex_engine::Captures| c.get(1).unwrap().as_str().to_uppercase()),
    "A",
);

// `escape` neutralizes metacharacters so a string matches literally — used when
// building a pattern that interleaves user text with wildcard fragments.
assert_eq!(escape("a.c"), r"a\.c");
assert!(Regex::new(&escape("a.c")).unwrap().is_match("a.c"));
assert!(!Regex::new(&escape("a.c")).unwrap().is_match("axc"));
```

## Fidelity

Cross-checked against the live `regex` crate across **100k+ pairs in ASCII mode**,
**80k+ in Unicode mode** (`\p{…}`, non-ASCII), and **60k+ case-insensitive**
(Unicode fold orbits) — zero `is_match` divergences. `find` is verified as a
leftmost + valid match over **40k+ random cases** (full construct space, multibyte
input) against `regex`'s anchored oracle, plus **35k+** `is_match` pairs across the
same space. `captures` is cross-checked over **72k+** existence checks and **39k+**
full-group comparisons vs `regex` (group boundaries agree wherever the overall span
does). `replace_all`/iteration is cross-checked over **84k+** match-sequence checks
and **84k+** replaced-output comparisons — all exact.

## Testing

```
cargo test -p regex-engine
```

## SafeX language evidence

The `safex_language_conformance` test compares an independent, test-only
denotational model to the checked production API over a bounded SafeX AST and
scalar-input domain. It compiles 4,329 AST renderings and checks 57 input
strings (246,753 AST/input pairs; two boolean modes produce 493,506 oracle
results and production comparisons). Compile and runtime errors fail the test.
This is bounded-domain conformance evidence, not a proof for all patterns or
assurance-report evidence. The model covers only selected class cases; the
representative alphabet, length bounds, and omissions are listed in
[SAFEX05](../../../specs/SAFEX05-rust-language-evidence.md).

The separate `safex_source_language` test uses an independent grammar
recognizer and the explicit 40-token fixture to check all 65,641 token-sequence
attempts through length three. This is bounded source-domain evidence, not an
all-source proof. On the current parser baseline the test intentionally records
source-language mismatches as failing regressions; it is not a release-ready
conformance result until that gate passes.

The package `BUILD` command passes invocation-local Cargo `--config`
test-profile overrides to `regex-engine` and its five named reference-regex
dependencies: `regex`, `regex-automata`, `regex-syntax`, `aho-corasick`, and
`memchr`. Each gets `opt-level=2`, with debug assertions and overflow checks
still enabled. Other Cargo test commands keep their normal workspace profile.

On a local four-core runner with Rust 1.100.0 and `RUST_TEST_THREADS=4`, the
default-profile control took 1769.188s. A temporary command-line profile run
took 320.440s. The exact package BUILD command also passed; Cargo reported
22.48s to compile and 295.96s across its test binaries, an approximate 318.44s
phase total because shell wall time was not captured. All runs passed the same
28 unit and eight cross-check tests with unchanged corpus counts. These local
results do not establish hosted CI timing or guarantee a sub-ten-minute CI run.

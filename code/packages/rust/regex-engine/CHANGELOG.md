# Changelog — regex-engine

## 0.9.0 — Unreleased

### Multi-line mode and scoped flags (#22595, legacy profile)

- `(?m)` now works. `^` also matches right after a `\n`, and `$` right before
  one, as in the `regex` crate. `\A`, `\z`, and `^`/`$` without `(?m)` still
  mean the two ends of the text.
- `(?flags)` anywhere in a pattern applies to the end of the enclosing group,
  and `(?flags:…)` scopes flags to a group, for `i`, `m`, `s` and `-`. Both
  were compile errors before (except a `(?…)` at the very start).

### Behaviour changes

- A leading `(?m)` used to be accepted and ignored. Patterns that have it now
  match at line breaks.
- An inline flag now overrides the builder: `(?-i)` or `(?-s)` turns off
  `case_insensitive(true)` or `dot_matches_new_line(true)`. Previously the two
  were OR-ed together.

### Limits

- `u`, `U` and `x` are still accepted only in a leading `(?…)`, where `U` and
  `x` have no effect; `regex` accepts them anywhere and implements them.
- The `checked` profile is unchanged and refuses every flag group.

### Compile memory is bounded (#22626, legacy profile)

- Repeating a class no longer copies its range table: every instruction
  compiled from one class atom shares one table. Compiling
  `\p{Alphabetic}{100000}` (also under `(?i:…)`) took about 600 MB and now
  takes about 6 MB. Matching is unchanged.
- New limit: a pattern may be at most 65,536 bytes.
- New limit: the class atoms written in a pattern may hold at most 4,194,304
  ranges between them (32 MiB). A repetition counts its atom once. A pattern of
  several thousand `\w`-sized atoms, which compiled before, is now a "compiled
  program too large" error.
- A long bracket class is merged while it is read, and a finished class keeps
  no spare capacity, so neither can grow past what the limit counts.
- The `checked` profile's limits and refusals are unchanged.

### Compile time is bounded

- Fixed a hang: repeating something that compiles to no instructions never
  reached the instruction cap, so `(?:(?:){100000}){100000}` (24 bytes) took
  30 seconds, and one more level of nesting far longer. A large body writing few
  instructions, such as thousands of `(?:)` repeated 100,000 times, took
  seconds too. A repeated body is now compiled once and its instructions
  duplicated. The compiled program, and so matching, is unchanged.

### Matching is bounded (#22639, legacy profile)

- New: `try_is_match`, `try_find`, `try_find_iter` and `try_captures` stop with
  `MatchBudgetExceeded` after `RegexBuilder::match_limit` work units (default
  `DEFAULT_MATCH_LIMIT`, 100,000,000; 0 refuses everything). `MatchBudget` and
  `try_is_match_with` share one budget across calls. A unit is one thread step;
  see the README.
- New: `Regex::program_size` and `Regex::class_range_count` report a compiled
  pattern's instructions and class-table ranges, for callers that limit what
  many patterns hold together.
- `captures_iter` and `replace_all` have no budgeted form.
- `find_iter`, `captures_iter` and `replace_all` now make one pass over the
  text, so `a*b|a` is linear: 20,000 characters took about 20 s and now take
  4 ms. Capture groups are read by a second run limited to each match. Matches
  and groups are unchanged.
- `is_match` returns at the first match found instead of following
  higher-priority threads on.
- The other methods remain unbounded.

### Qualification pins

- Refreshed the scalar-receipt source digests for the changed `ast.rs`,
  `lib.rs` and `program.rs`.

## 0.8.0 — Unreleased

### Anchors and code-point escapes (legacy profile)

- `\A` and `\z` match at the start and end of the text, whatever flags are set.
- `\xNN`, `\uNNNN`, `\UNNNNNNNN` and the braced `\x{…}`, `\u{…}`, `\U{…}` (1
  to 8 hex digits) name a code point, inside or outside a class, including as
  range endpoints. They case-fold under `(?i)` like literal characters.
- Surrogates, values above U+10FFFF, empty or unclosed braces, too few or
  non-hex digits, and `\x80`–`\xFF` under `(?-u)` are compile errors.
- All of these were compile errors in 0.7.0, so no accepted pattern changes
  meaning.
- Unlike `regex`, braces take at most eight digits, even leading zeros.
- The `checked` profile is unchanged and still refuses all of them.

### Qualification pins

- Refreshed the scalar-receipt source digest for the changed `ast.rs`.

## 0.7.0 — Unreleased

### Negated escapes inside bracket classes (#22557)

- `[\S]`, `[\D]`, `[\W]` and `[\P{…}]` now contribute the complement of their
  set. They were parsed as the letters `S`, `D`, `W` and `P{…}`, so `[\S]` did
  not match `a`, while `[^\S]` and `[^\s\S]` did. Answers now agree with the
  `regex` crate, including `[\P{M}]` under case-insensitivity, where the
  property is case-folded before it is complemented.

### Behaviour change: unknown escapes are compile errors

- `Regex`/`RegexBuilder` no longer take an unrecognised escape as a literal.
  Only ASCII punctuation (other than `<` and `>`) may be escaped beyond the
  supported classes, assertions and `\n \r \t \f \v \0`. Patterns using `\q`,
  `\1`, `\a`, `\A`, `\z`, `\x..`, `\u....`, `\<`, `\>` or an escaped non-ASCII
  character now fail to compile, as do `\b`, `\B` and `\0` inside a class.
- The `checked` profile is unchanged; it already refused these.

### Qualification pins

- Refreshed the scalar-receipt source digests for the changed `ast.rs`,
  `checked.rs` and `lib.rs`.

## 0.6.0 — Unreleased

### Curated SafeX diagnostic compatibility

- Added a small public-API fixture for the SAFEX13 named-backreference
  discriminator and the distinction between `\0` and literal U+0000. The
  fixture asserts normative IDs and UTF-8 byte spans and remains partial; it
  does not classify the full SAFEX10 source domain or close issue #21175.
- Named-backreference diagnostics now stop at the public `\k<` discriminator,
  without scanning the optional name or closing `>` in checked compilation.
- Updated the existing checked diagnostic regression assertion to pin that
  three-byte discriminator span directly.
- Refreshed the source-bound scalar receipt pins for the checked-profile AST
  and test-only checked diagnostic span assertion.

### Bounded SafeX run receipts

- Gate the Linux-only process capture imports and helper type to Linux so Windows Clippy no longer treats unused runner internals as errors; non-Linux bounded runs still refuse with `Unknown`.
- Added source-linked, bounded fragments to the live SafeX source and API loops and a fixed local runner/verifier for the two targets. Receipts bind selected source, Cargo artifacts, actual process results and bounded output sidecars. The outcome digest remains an unsigned local harness observation, not an independent semantic proof or attestation.
- Corrected the 13-test API inventory and CI path selection for the receipt contract. Runner-created temporary and staging directories now use owner-only permissions on Unix, and source-mutant cleanup aggregates restoration and non-forcing worktree-removal errors.
- Source-linked outcome rows now encode `CompilerInvariant` as a distinct unexpected compiler error while retaining mismatch handling; it is never folded into a supported rejection or successful outcome.
- Source-oracle fragments now record unsupported and invalid-syntax counts from the live rejection branches and assert their completed report counters and row total before optional emission.

### Bounded checked VM model tests

- Added finite model comparisons for three checked-compiler-produced VM graphs over 15 short ASCII inputs in `FullMatch` and `Search`, including exact and one-under work-budget checks. This regression evidence does not establish compiler correctness or source-language semantics.

### Structured SafeX compile diagnostics

- Checked compilation now returns stable diagnostic IDs and optional UTF-8 byte
  spans for invalid syntax, unsupported constructs, and resource-limit refusals.
  Global configured-ceiling refusals may have no source span. Legacy parser
  compatibility behavior is unchanged.

### Checked SafeX compile and boolean runtime

- Added an additive `checked` API with private `CheckedPattern` construction,
  an explicit case-sensitive v0 grammar, independent compile limits, and typed
  invalid, unsupported, and resource-limit errors. The checked profile rejects
  unknown escapes rather than silently treating them as literals.
- Validate the checked compiler's emitted VM program before constructing a
  `CheckedPattern`; malformed compiler output returns the distinct static
  `SFX-INT-001` diagnostic. The bounded scan's instruction and explicit-range
  inspection cost is precharged to the existing compile-step budget; legacy
  compilation is unchanged.
- Added bounded `FullMatch` and single-pass `Search` boolean operations with
  independent UTF-8 input admission, scalar decode steps, VM work steps, live
  thread, and VM workspace limits. The borrowed `&str` path does not allocate a
  decoded copy. `Ok(false)` is reserved for a completed no-match; limit errors
  remain typed errors with no legacy-engine fallback.
- Captures, extents, iteration, and replacement remain outside the checked v0
  runtime until their own resource accounting is implemented.
- Extracted the checked explicit-range predicate into a private scalar helper.
  The caller retains its existing per-probe work charge and binary-search
  transitions; tests cover interval boundaries, reversed endpoint priority, and
  checked positive/negated classes with multiple ranges.
- Added a test-only source-bound receipt adopter for the selected scalar helper.
  It binds the reviewed eight-file source frame to a separate bit-level model,
  reconstructs the expected WIR obligation, and replays the retained DRAT
  artifact. The receipt keeps source-to-WIR semantics assumed and production
  linkage unestablished; it is not a source-level proof or language-wide claim.
- Positive receipt exports require a fresh output directory and exclusively
  create every artifact file, refusing existing paths and symlinks without
  truncating their contents.

### Unicode scalar qualification

- Add an ignored, fixed-domain Unicode scalar qualification for four source families and UTF-8 marker offsets; its finite scope and exclusions are specified in SAFEX14.

### SafeX evidence development

- Added a test-only bounded AST/input enumerator and independent denotational
  evaluator, then compared every declared AST/input/mode row against the
  checked compile and boolean APIs. This establishes bounded-domain agreement
  only; selected classes, full grammar, all inputs, and assurance-report claims
  remain outside this evidence.
- Added an independent source grammar recognizer and a codepoint-addressed
  40-token fixture for bounded `T^0` through `T^3` source checks. It exposes
  parser acceptance gaps on the current baseline and is not a passing
  conformance claim yet.

Adds **`replace_all`** and the match **iterators** — the last engine capability
before engram-core can point its media-tag `replace_all` at this engine and drop
the third-party `regex` crate entirely (Phase D4).

### Test runtime

- The `regex-engine` BUILD command passes invocation-local Cargo `--config`
  test-profile overrides for `regex-engine` and its five reference-regex
  dependencies (`regex`, `regex-automata`, `regex-syntax`, `aho-corasick`, and
  `memchr`). Each is built with `opt-level=2`, while debug assertions and
  overflow checks remain enabled. The shared workspace profile is unchanged.
  On a local four-core runner with Rust 1.100.0 and `RUST_TEST_THREADS=4`, the
  default-profile control took 1769.188s and the temporary command-line
  candidate took 320.440s. The exact package BUILD command also passed: Cargo
  reported 22.48s to compile and seven test-binary durations totaling 295.96s,
  an approximate 318.44s phase total (shell wall time was not captured). All 28
  unit tests and eight cross-check tests passed with the same corpus counts.
  These are local results, not hosted CI timings.

### Added

- `Regex::replace_all(text, rep) -> Cow<str>` (borrows unchanged when there is no
  match). `rep` is a [`Replacer`]: a closure `FnMut(&Captures) -> String` (the form
  engram's media replacement uses), or a replacement **string** with `$N`/`${N}`
  numbered-group references and `$$` for a literal `$`.
- `Regex::find_iter` / `Regex::captures_iter` — iterators over the leftmost,
  **non-overlapping** matches. Iteration matches the `regex` crate: resume at the
  previous match's end, and skip an empty match sitting exactly at that end (so an
  empty-capable pattern inserts between characters without doubling at the seams).

### Verified

- Cross-checked vs the live `regex` crate: **84k** iteration checks (the sequence
  of match byte ranges agrees, incl. the empty-match non-overlap rule) and **84k**
  `replace_all` output comparisons — wherever the two engines iterate identically,
  the replaced output (with a `$0`/`$1`/`$$` replacement string) is byte-identical.
  5 new unit tests cover the closure and string replacers, empty-match semantics,
  and both iterators. Full `cargo test -p regex-engine` green; clippy + fmt clean.

## 0.5.0 — Unreleased

Adds **capture groups** — `Regex::captures` — the second half of Phase D3, on the
way to `replace_all` and dropping the `regex` crate from engram-core (D4).

### Added

- `Regex::captures(text) -> Option<Captures>` and the `Captures` type
  (`get(i)` → the `i`-th group's `Match` (0 = overall), `len`, `is_empty`).
  Group boundaries use the same leftmost-first Pike-VM priority as `find`;
  non-participating groups report `None`. Byte offsets throughout.
- Capturing groups now compile to `Save` instructions bracketing the body
  (slots `2g`/`2g+1`; slots `0`/`1` are the overall match). Threads on the
  `captures` run carry a **copy-on-write** (`Rc`) slot vector — branches share one
  allocation until a `Save` writes — so the common case stays cheap. `Save` is an
  epsilon no-op for `is_match`/`find`, so those paths are unchanged.

### Changed / guarded

- A pattern with more than **1000 capturing groups** is now rejected at build time
  (`MAX_GROUPS`) — a DoS guard on per-thread slot state, analogous to the existing
  nesting/repeat/program-size caps. Engram's media-tag regex has 3 groups.

### Verified

- Cross-checked against the live `regex` crate: **72k** existence checks (a match
  is reported iff `regex` matches) and **39k** full-group comparisons — wherever
  the two engines agree on the overall span, *every* capturing group's byte range
  agrees, across greedy/lazy quantifiers, alternation, nested groups, and multibyte
  input. (Group comparison is skipped only where `regex`'s own unanchored search
  reports a non-leftmost overall match — the corner already characterized for
  `find`.) 8 unit tests incl. non-participating branches, quantified-group
  last-iteration capture, the media-pattern shape, and the group-count reject.

## 0.4.0 — Unreleased

Adds the overall **match extent** — `Regex::find` — the first half of Phase D3
(match extents), on the way to `captures`/`replace_all` and dropping the `regex`
crate from engram-core entirely (D4).

### Added

- `Regex::find(text) -> Option<Match>` — the leftmost match's byte range and
  substring (`Match::start`/`end`/`as_str`/`range`). Leftmost-first with greedy
  quantifiers preferring more (the `regex` crate's default); reports **byte**
  offsets that index directly into the searched `&str`.

### Changed

- Star/plus compilation now yields the `regex` crate's extent for **nullable
  loops**. `e{n,}` (n ≥ 1) loops back to the body start; `e*` with a nullable body
  compiles as an optional-plus so an empty iteration routes to the loop exit at the
  correct priority (`(a?)*`/`(a*)*` on a run ⇒ the whole run; `(a??)*`/`(a??)+` ⇒
  the empty match — all matching `regex`). Purely a thread-priority change; the
  accepted language, and thus `is_match`, is unchanged.

### Verified

- `find` is checked against the live `regex` crate by its *defining properties*
  rather than a byte-identical span — on adversarial patterns the `regex` crate's
  own unanchored `find` returns non-leftmost results that its anchored matcher
  contradicts, so its `find` is the wrong oracle. Using its **anchored** matcher as
  an independent oracle, **40k+** random cases (greedy *and* lazy quantifiers,
  alternation, nested groups, nullable loops; multibyte inputs) confirm every
  reported span is a **valid** match at the **leftmost** start, and every `None`
  means no match anywhere. A separate **35k+** boolean cross-check confirms
  `is_match` agrees with `regex` across the same full construct space. Exact greedy
  extents — including the nullable-loop fixes (`(a?)*`⇒whole run, `(a??)*`⇒empty) —
  are pinned by 16 hand-verified unit tests.

## 0.3.1 — Unreleased

Adds the small `escape` helper engram-core's glob/search-pattern builder needs,
completing the API surface for Phase D2 (pointing engram-core's boolean search
at this engine).

### Added

- `regex_engine::escape(text) -> String` — escapes every regular-expression
  metacharacter so `text` matches literally. Mirrors `regex::escape` (same
  metacharacter set as `regex-syntax`), so an interleaved glob source built from
  escaped literals plus `*`/`_` wildcard fragments is byte-identical whether the
  old (`regex`) or new (`regex_engine`) path builds it. Unit-tested for
  metacharacter neutralization and literal round-trip.

## 0.3.0 — Unreleased

Adds **Unicode simple case folding** to `(?i)` matching — the last engine
capability needed before pointing engram-core's case-insensitive search
(`re:` / whole-word / glob) at this engine (Phase D2).

### Added

- `case_insensitive` / `(?i)` now uses **Unicode simple case folding** in Unicode
  mode (ASCII folding under `(?-u)`), matching the `regex` crate. Handles the
  tricky orbits a naive upper/lower closure misses — Greek `σ`/`ς`/`Σ`, the
  Kelvin (U+212A) and Ångström (U+212B) signs, long-s `ſ`, titlecase digraphs.
- Generated `casefold.rs` (1454 case-fold orbits over 2938 cased characters),
  produced once via the `regex` crate as oracle then frozen; orbit lookup is a
  binary search, and class folding checks each of the (small) orbit's members.

### Verified

- New cross-check vs the live `regex` crate's `(?i)` (Unicode) across **60k+
  random (pattern, input) pairs** built from cased characters incl. the tricky
  orbits — zero `is_match` divergences. The D0 ASCII and D1 Unicode cross-checks
  still pass. 13 unit tests; clippy + fmt clean.

## 0.2.0 — Unreleased

Phase D1 of the Engram zero-dependency program: **Unicode-aware character
classes**, so the engine matches the `regex` crate in its default (Unicode) mode.

### Added

- Unicode `\d \w \s` (and negations) — on by default, matching `regex`; `(?-u)`
  selects the ASCII sets.
- Unicode general-property classes `\p{Alphabetic}`, `\p{Mark}` (a.k.a. `\p{M}`),
  `\p{Nd}`, and their `\P{…}` negations — usable standalone and inside `[...]`.
- `\b` word boundaries use the Unicode word set in Unicode mode.
- Inline `(?u)` / `(?-u)` flag toggling (including in combined groups like `(?i-u)`).
- Generated `unicode_tables.rs` (WORD/DIGIT/SPACE/ALPHABETIC/MARK/ND ranges),
  produced once from the `regex` crate then frozen; class membership is by binary
  search over sorted, merged ranges.

### Verified

- Cross-checked against the live `regex` crate in **default Unicode mode** (no
  `(?-u)`) across **80k+ random (pattern, input) pairs** using Unicode classes and
  non-ASCII inputs (accented Latin, combining marks, CJK, Greek, Arabic-Indic /
  Devanagari digits, non-breaking space) — zero `is_match` divergences. The
  ASCII-mode cross-check from D0 still passes.

### Not yet included

- **Unicode case folding**: `case_insensitive` still folds ASCII only. Non-ASCII
  case pairs (e.g. `é`/`É`) are added when the case-insensitive search uses are
  wired (Phase D2). Match **extents** (`find`/`captures`/`replace_all`) remain
  deferred to D3.

## 0.1.0 — Unreleased

Initial release: the ASCII-mode `is_match` core of a zero-dependency,
linear-time regular-expression engine, created to remove the third-party `regex`
crate from the Engram stack (Engram zero-dependency program,
`code/specs/engram-zero-dep-plan.md`, Phase D0).

### Added

- Parser (`ast`): literals, `.`, `\d \D \w \W \s \S` (ASCII) + escaped
  metacharacters, `[...]`/`[^...]` classes with ranges, `(...)`/`(?:...)`,
  `|`, `* + ?` and `{m}`/`{m,}`/`{m,n}` (greedy or lazy), `^ $`, `\b \B`, and
  leading inline flags `(?i)`/`(?s)`.
- Compiler + **Pike VM** (`program`): Thompson-NFA simulation with leftmost-first
  priority — **O(pattern × input)**, immune to the catastrophic backtracking that
  afflicts naive engines on user-supplied `re:` patterns. `is_match` tracks only
  program counters (no per-thread capture vectors), so a pattern with many groups
  cannot blow up memory.
- **DoS hardening** (from security review): a parser nesting-depth limit (250)
  rejects `(((…)))` bombs instead of overflowing the stack; a `{m,n}` bound
  ceiling (100 000) plus in-loop compile-size checks reject `a{0,4000000000}`
  and `a{4000000000}` at parse time instead of allocating/spinning; the
  epsilon-closure is iterative (no recursion); and a compile-size cap bounds the
  program. Regression tests reproduce each attack pattern.
- Public API: `Regex::new`, `RegexBuilder` (`case_insensitive`,
  `dot_matches_new_line`), and `is_match`.

### Verified

- Cross-checked against the live `regex` crate (in `(?-u)` ASCII mode) across
  **100k+ randomly-generated (pattern, input) pairs** plus a case-insensitive
  sweep — zero `is_match` divergences. (`regex` is a dev-dependency for the gate
  only.)

### Not yet included

- Match **extents** (`find`/`captures`/`replace_all`): getting exact boundaries
  right for *nullable loops* (e.g. `(a?)*`) is a separate sub-problem, added in a
  later, separately-verified change. Engram needs extents only for one fixed
  pattern (the media-tag replacement).
- Unicode-aware classes (`\w`/`\d`/`\s` in Unicode mode, `\p{Alphabetic}` etc.):
  a follow-up adds generated Unicode tables. Today classes are ASCII.

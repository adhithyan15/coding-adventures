# F13 — Lexer scan cost: charging what a scan examines

**Status:** proposed 2026-12-18 and revised the same day after round 1 of
its security review. Specification only; nothing is built.
Tracks issue #21944. It closes the class of problem behind #21925 (block
comments), #21933 (template substitutions) and the part of #21941 that the
F12 scan cache leaves open. The owner chose on 2026-12-18 to ship Rust F12
phase 2b and fix this whole class in one follow-up.

Builds on [F04](F04-lexer-pattern-groups.md) (pattern groups),
[F10](F10-declarative-lexer-modes.md) (modes, regions, `refuse`) and
[F12](F12-parser-driven-lexical-goals.md) (re-reading, the token source and
its work budget). It amends F12 §7 (see *What changes for existing pieces*).

**The governing rule** is F12's: the `lexer`, `parser` and `grammar-tools`
packages never name a language, a token kind or a keyword. Everything below
is stated for an arbitrary pattern in an arbitrary `.tokens` file. Tests in
the shared packages use toy grammars. Regressions that use a real grammar
belong to that language's packages.

**Why a new spec and not an F12 amendment.** Most of this problem has nothing
to do with parser-driven lexing. Plain `tokenize()` has it in every port, for
every grammar, with no `relex:` section anywhere (#21925, #21933). The fix
also has to reach grammar-tools (a lint), F10 regions and F12's external
scanners. F12 is already about 500 lines long and has its own rollout, gated
by owner decision 3. A separate contract lets the `tokenize()` part ship in
every port independently, and the F12 tracks still cite it. This follows the
repository's convention: F10 extended F04, and F12 built on F10, each in its
own file. F12 receives only a short pointer amendment.

## The problem

A lexer tries patterns at a position. The engine **examines** some prefix of
the remaining text and then reports either a match of length *m* or no match.
Every work limit in the repository charges *m*, the units the token
**consumed**. None of them charges what the engine examined.

```text
pattern  BLOCK_COMMENT = /\/\*([^*]|\*[^\/])*\*\//
text     a / * a / * a / * a / * ... a / *  (no closing */ anywhere)
              ^ scan here: reads to EOF, fails        consumed 0
                    ^ next "/*": reads to EOF again     consumed 0
```

Each failed scan costs O(remaining) and is charged nothing, or one unit. If
the same pattern can start again *inside* the region it just read through,
the total is quadratic. Three shapes are known:

| Path | Shape | Measured | Issue |
|---|---|---|---|
| `tokenize()` | a skip pattern retried at every `/*` of `"a/*" × k` | TS ts5.8: 1.4 s at k = 20 000, 5.3 s at 40 000 | #21925 |
| `tokenize()` | a region closer retried at every unmatched `}` after `` `${ `` | Rust: 0.8 s at 20 KB, 12 s at 80 KB | #21933 |
| F12 re-reading | the first peek in a `relex:` target mode at each attempt position | Rust 2b: 0.24 s at 20 KB, 3.06 s at 80 KB; work 360K of a 2.33M budget | #21944 |
| F12 re-reading | the same scan repeated on every rewind | Rust: 47 s at 300 KB (fixed by the scan cache) | #21941 |

Why every existing limit misses it:

- **`tokenize()` has no work budget at all.** Its only limits are the token
  count and F10's caps, which bound the *grammar's* size, not the input's
  work.
- **F12's work budget charges `1 + consumed` per token lexed.** The budget is
  `16 × rules × tokens seen + 8 × characters seen + 2^20` (Rust
  `grammar_parser/relex.rs`, TS `grammar-parser.ts`; F12 itself never wrote
  it down). A scan that reads 80 KB and fails adds 1 or 2 units to it.
- **The F12 scan cache** (Rust 2b, `grammar_lexer.rs`, "F12: the scan cache")
  makes each (position, group) scan happen at most once, so rewinds no longer
  repeat work. But the parser peeks a mode at positions that `tokenize()`
  never scans in that mode. The *first* scan at each such position is still
  charged for what it consumed. Attempts are capped at `4 × re-readable
  tokens + 64`, which grows linearly, so the total is O(n²) under every
  limit.
- **F10's region rule** ("Leaving a region without its closer") bounds one
  instance, #21933, to one failed scan per frame. Its own text notes that it
  depends on the region's patterns starting with the closing bracket.

### Why the fix is accounting, not only grammar hygiene

The tempting fix is to ban such patterns. That cannot work, for two reasons.

1. **Patterns that read without bound and then fail are normal.** Nearly
   every language has them: block comments (C family, CSS, SQL), nested
   comments (OCaml, Haskell, Rust, Swift; F04 push/pop), string and character
   literals, regular-expression literals (JS, Ruby, Perl, awk), template and
   interpolated strings, raw strings with chosen delimiters (`r#"…"#`, C++
   `R"d(…)d"`, Lua `[==[…]==]`), triple-quoted strings, heredocs (F12
   external scanners), Markdown fences. A grammar cannot lex these languages
   without them.
2. **Rewriting a grammar fixes `tokenize()` but not peeks.** Option A of
   #21925 adds an "unterminated comment" token that consumes to EOF. That
   moves `tokenize()`'s cursor past the region its failed scan examined, so
   the scan is not repeated. An F12 peek does not move the cursor: the parser
   asks "is there a `T` here in mode `m`?", gets an answer, and asks again at
   the next attempt position. A regular-expression literal pattern that
   admits `/` inside a class, peeked at each `/` of `/[/[/[…` on one long
   line, reads to the end of the line every time. However the grammar is
   written, that read is real work, and only charging it bounds it.

So the **required** layer measures and charges what scans examine (§§ *Cost
model*, *Mechanisms*). Grammar-level checks and rewrites are **defense in
depth** (§ *Defense in depth*). Each layer is assumed to fail on its own,
in the spirit of CLAUDE.md principles 18 and 19.

## Definitions

- **Unit.** The unit a port's engine steps over in the mode the port compiles
  it with. Each port also has an **index**, the coordinate it slices and
  addresses the source by in O(1); the index can differ from the unit. The
  *Engine profiles* table (under M2) fixes both for every port. Every count
  and budget below is in the port's unit, and `n` is the length, in units,
  of the text the engine actually sees. For a port that lower-cases the
  source for a case-insensitive grammar (Python `source.lower()`, Ruby
  `source.downcase`), that is the lower-cased text, so the meter needs no
  case model there. Lower-casing can change the length: Python turns `İ`
  into two code points. Mapping token positions back to the original text
  is a pre-existing question outside F13. Ports differ by at most a factor
  of 4, which matters for no limit below.
- **Scan.** One attempt to match one pattern *P*, anchored at offset *p*, in
  the context the port gives it today. A pattern whose E1 position guard
  fails is not scanned and costs nothing.
- **Inspect.** A scan inspects position *q* if the matcher compares the unit
  at *q* against something: a literal, a class, or a test for end of input.
  The units a zero-width assertion looks at count as inspected too. Which
  units those are depends on the engine; the *Engine profiles* table says.
  For example, `$` at *q* in JavaScript (no `m` flag) looks at *q* only. In
  Python and PCRE it means "at the end, or before a final newline", so it
  looks at *q* and *q + 1*, and further under PCRE's CRLF newline
  conventions. `\b` at *q* looks at *q − 1* and *q*. Lookahead and lookbehind
  bodies are inspected like any other text.
- **Reach `R(P, t, p)`**, the semantic quantity: the smallest *r* such that
  every text that agrees with *t* on `[p, p + r)` gives the same scan result,
  whatever follows, including nothing. Any correct matcher that reads left to
  right must read at least *R* units, so *R* is what the problem forces on
  any engine.
- **Examined `E`**, the reported quantity: the number of units from *p*
  through the last position the mechanism of § *Mechanisms* says was
  inspected, capped at the remaining length. A sound mechanism reports
  `E ≥ R`.
- **Consumed `m`**: the match length, or 0 for no match.
- **Static bound `S(P)`**: the most units a scan of *P* can inspect if *P*'s
  language is finite. It is computed over the **meter program**, the
  over-approximated NFA of § *Mechanisms* M2, not over the pattern text. So
  it includes every widening the meter makes: the 1–3-unit runs for folded
  non-ASCII literals, skippable units and so on. Under Onigmo, `(?i:ßß)`
  matches `ssss`, which is four units, while a count over the pattern text
  would give 3. `S(P)` is the longest path, plus the right reach of the
  final assertions (one unit for the stop test, two for Python's `$`, and
  so on, per profile), plus the longest reach of a lookahead. `S(P) = ∞` for
  a program with any loop. Rust's M1 has no meter program and uses
  `maximum_len()` of the pattern's HIR, which already reflects its own case
  folding.
- **Allowance `A(P)`**: `S(P)` if `S(P) ≤ A_MAX = 64`; otherwise `2`. A large
  finite bound is treated exactly like an unbounded one. Without this,
  `/\*[\s\S]{0,65535}?\*/` on `"/*" × 32768` would read 64K units per scan
  at zero overread.
- **Overread `O = E ⊖ m ⊖ A(P)`**, where `⊖` is saturating subtraction (never
  below 0): what the scan examined beyond its token and a small constant.
  All budget arithmetic in this spec saturates. No subtraction underflows,
  and no addition wraps.

Worked examples (`·` marks end of input, `⏎` a newline):

| Pattern | Text at *p* | *m* | *E* | *O* | Note |
|---|---|---|---|---|---|
| `[a-z]+` | `abc!` | 3 | 4 | 0 | inspects `!` to stop |
| `"[a-z]*"` | `"aaaa!` | 0 | 6 | 4 | fails at `!` |
| `/\*([^*]\|\*[^/])*\*/` | `/* abc·` | 0 | 6 | 4 | reads to EOF |
| `ab*c\|a` | `abbbx` | 1 | 5 | 2 | the first alternative reads ahead, fails, then `a` wins |
| `x[x ]*!` | `x x x·` | 0 | 5 | 3 | the #21944 reproducer, per attempt |
| `"instanceof"` | `in(` | 0 | 3 | 0 | finite: `A = S = 11` |
| `[a-z]+$` (Python) | `abc⏎x` | 0 | 5 | 3 | `$` looks at `⏎` and `x`; no match |

A healthy grammar on ordinary text has `O = 0` for nearly every scan. Most
patterns fail at their first or second unit, and a successful scan inspects
one unit past its match. Overread is the signature of the problem shapes.

## The cost model

### 1. Every scan is metered

Each port routes every scan through one metered entry point. That includes
token patterns, skip patterns, the F10 inherited pass, region patterns, the
patterns tried while sizing a `LEX_ERROR` token (TS `_firstMatchLength`) and
the indentation-mode matcher. The entry point returns the scan result and
*E*. No other code calls the engine's match API. A unit test checks this by
counting engine calls against metered calls, as Rust's `REGEX_SEARCHES`
counter already does. A source-level check in the port's tests looks for
engine calls outside the metered module.

### 2. The overread counter

The lexer keeps a counter `overread: u64`, the sum of *O* over every fresh
scan. The counter only ever grows:

- It is **not part of a snapshot**. `restore` leaves it alone. Otherwise a
  parser could rewind the counter along with the cursor and spend the same
  allowance twice, laundering the work.
- It survives `next_token_in_mode` overrides, mode changes and deferred
  errors.
- It is exposed as `overread()` (Rust `fn overread(&self) -> u64`, TS
  `overread(): number`, and so on), and `ResumableLexer` / the TS lexer
  contract gain the method.

### 3. The lexer's own budget (new; `tokenize()` and incremental)

```text
overread  ≤  OVERREAD_FACTOR × n  +  OVERREAD_BASE        n = source length
OVERREAD_FACTOR = 16,  OVERREAD_BASE = 2^20
```

The lexer checks this after every scan. In `tokenize()` a breach raises a
`LexerError` with the message `lexer scan budget exceeded`. On the
incremental path it becomes the sticky lexer failure that F12 phase 1
already defines. The token source then reports `the lexer failed: …` and the
parse fails closed. The budget is the lexer's own, so it holds whoever drives
the lexer: `tokenize()`, the F12 token source, or a future caller.

`n` is known before the first scan, so the limit does not grow as the input
is read.

**The budget cannot be switched off.** The owner decided this (decision 1),
and the rules below make it hold in code:

- **Validated constants.** The lexer accepts the two constants only as a
  `ScanBudget` value. Its constructor checks that both are finite,
  non-negative integers no larger than `FACTOR_MAX = 64` and
  `BASE_MAX = 2^24`. Anything else is a construction error, never a silent
  clamp: `Infinity`, `NaN`, `-1`, a float, or `u64::MAX`. So the widest
  budget any caller can build is `64 n + 2^24`.
- **Only the application raises it (CLAUDE.md §18).** Shared and language
  packages take a `ScanBudget` from their caller and may only **attenuate**
  it with `budget.lower(factor, base)`, which keeps the smaller of each pair.
  `lower` validates its arguments exactly as the constructor does, before it
  takes any minimum. Otherwise `Math.min(16, NaN)` would be `NaN`, a silent
  off switch, and Python's `min` gives a different answer depending on where
  the `NaN` sits.
- **Raising above the default needs a `ScanBudgetGrant`**, and only
  application code, under `code/programs/`, may create one. **In every
  port this is enforced by convention plus a source scan, not by the
  language.** Any library that depends on the lexer can import whatever
  module or entry point mints a grant, and in several ports it can also
  use reflection or dynamic construction. The layers:
  - **The hard maximums** (`64 n + 2^24`) are the only bound that holds
    everywhere. A grant, forged or not, cannot pass them.
  - **The source scan:** in every port, a test fails if code under
    `code/packages/` creates a grant or imports the grant-minting entry
    point.
  - **A dependency-level gate, where the build allows.** In Rust, the
    grant constructor sits behind a Cargo feature (`application-grants`)
    that only crates under `code/programs/` enable. In TypeScript and Dart,
    it is a separate package export or library that only `code/programs/`
    packages list. A check in the build tool fails if a package under
    `code/packages/` enables that feature or lists that export. This makes
    the convention visible in dependency manifests, which review reads. It
    does not make it unforgeable.
  - **Typing**, such as a private field or an unexported constructor,
    stops accidental construction. It does not stop a determined caller,
    and the spec does not claim it does.
- **No hidden off switch.** The test-only modes in *Test obligations* 3 and
  4 (the legacy mode without a meter and the meter reporting `E = m`) exist
  only in test builds. In Rust they are `#[cfg(test)]`. In other ports they
  live in test sources that are neither exported nor shipped in the
  published package. A negative-control test, using only the public API,
  checks that no setting stops `"a/*" × k` from being refused.

**The refusal is sticky.** Once the budget is exceeded, an `exceeded` flag
is set. Like the counter, it never resets and is not part of a snapshot.
The lexer checks it **before** every scan and every scan-cache hit, as
well as after every scan. A restored or re-entered lexer therefore cannot
lex one more token after a refusal.

**Why this shape.** Overread excludes the token's own text. A file whose
tokens are all long (one 10 MB string literal) therefore costs no overread,
and a single huge comment never trips the budget. Each pattern that reads a
run and then fails pays for the run. A number pattern with a fraction, tried
before the integer pattern, pays for the digits once per number. That stays
below `16 n` unless more than 16 patterns all read through the same text and
fail, and the headroom test (§ *Test obligations*, 6) measures the real
ratio for every grammar.

**The reproducers under this budget.** For #21944 at 80 KB, each attempt
overreads about `n − p` units, so the sum is about n²/4 ≈ 1.6 × 10⁹. The
budget is `16 × 80 000 + 2^20 ≈ 2.3 × 10⁶`. The lexer refuses after a few
dozen attempts, having examined about 2.3 MB: milliseconds rather than 3 s.
`"a/*" × k` and `` `${ `` followed by `}` × N behave the same way in
`tokenize()`.

### 4. The F12 token source charge

The token source's charge for a freshly lexed token becomes

```text
work += 1 + (offset_after − offset_before) + (overread_after − overread_before)
```

The old charge remains as a floor, and the new term only adds to it. A port
whose overread counter is broken therefore degrades to today's behaviour; it
never gets worse. The F12 budget formula does not change, because ordinary
code adds almost no overread (*O* is 0 for nearly every scan). Two
independent limits now bound a re-reading parse. The lexer's budget bounds
total overread by `16 n + 2^20` whatever the parser does. The parser's
budget bounds everything else, the overread it saw included.

### 5. Caches

- **The lexer's scan cache** (F12, keyed by position and group) stores *O*
  with each entry, next to the hit. A **miss** charges *O* to the overread
  counter once. A **hit** charges no overread: the scan was not repeated.
  Building the token from a hit copies `m` units, and the token source
  already charges that as `offset_after − offset_before`.
- **The token source's reading cache** (a token reused for an index and
  mode) charges `1 + len(token.value)` rather than 1. Reusing a reading
  clones the token, which costs its length in ports whose strings are not
  shared. The rule is the same in every port, whatever its string
  representation, so budgets do not drift between ports. This settles the
  INFO note in #21944.
- **A capped scan is never cached.** A scan that stopped at the budget cap
  (§ *Mechanisms*) produces a refusal, not an entry. Its partial result
  would be wrong for any later reader.
- **Without a scan cache**, a port's repeated scans are charged on every
  repetition and the budget refuses the input. So the cache is a
  performance feature, not a safety requirement. The TS follow-up of #21941
  is still recommended, so that legitimate re-reading stays cheap.

### 6. External scanners (F12)

The lexer gives an external scanner a `ReadOnlyText`. Under F13 that view
**charges every call** for the units that call reads. The scanner's *E*
for one invocation is the **sum** of those per-call charges, not the
furthest offset it touched. *O* uses `A = 2` and the returned length as
*m*:

```text
E_scanner = Σ over calls c of charge(c)          O = E_scanner ⊖ m ⊖ 2
```

| Method | `charge(c)`, in units |
|---|---|
| `unitAt(i)` | 1 |
| `slice(i, j)`, with `j − i ≤ SLICE_MAX = 65 536` units | `max(1, j − i)` |
| `find(needle, from, limit)`, with `1 ≤ len(needle) ≤ SLICE_MAX` | the distance searched (to the match's last unit, or to `min(limit, end)` when the search fails), plus `len(needle)` |
| `length()` | 1 |

**Why a sum, and not the furthest offset.** The furthest offset leaves
re-reads free, and nothing limits the number of calls. A heredoc scanner
that loops `find("\n")` and then `slice(i, i + L)` to compare each line
with an `L`-unit delimiter reads about (n/2) × L units over a body of
short lines, yet its furthest offset is about *n*. The sum charges exactly
that (n/2) × L.

**Why a sum, and not a cap.** The alternative was a cap: total reads per
invocation at most `c × (furthest − offset + 1)`, with a scanner error
beyond it. The sum was chosen for three reasons:
- **The charge matches the work.** Each method's running time is O(1) plus
  time linear in its charge (below), so the sum is the scanner's reading
  work up to a constant. That is the same invariant as every other scan in
  this spec.
- **No new constant and no new failure mode.** A legitimate scanner that
  re-reads a bounded amount per line is charged honestly, and is refused
  only by the same `16 n + 2^20` budget as everything else. A cap would
  need a constant *c* that must be big enough for every real scanner and
  small enough to bound a malicious one, and a scanner just over it would
  fail even on a small file.
- **One mechanism.** The overread counter, the budget and the sticky
  refusal already exist; a cap would be a second limit with its own error
  path.

The counter takes each call's charge as the call happens, and a call that
would cross the remaining budget refuses before it reads. That limits the
number of calls as well: every call costs at least 1.

**What this does not cover.** Computation a scanner does without reading
the text, such as a loop over its own state, is host code like an F04
callback (*What is not covered*). F13 bounds how much a scanner reads, not
everything it does. The measurement is a charge for reading; it is not a
claim about the scanner's total cost.

Every method costs O(1) per call plus time linear in the units it reports
reading (condition 4 of the *Mechanisms* contract):
- **`find` is linear in the worst case:** O(distance + len(needle)), which
  is its charge. The
  shared `lexer` package implements it itself (Knuth–Morris–Pratt, two-way,
  or a Z-function). It must not hand the search to the host's substring
  search unless the host documents a linear worst case (Rust's `str::find`
  uses two-way). A naive search is O(distance × len(needle)), while only
  the distance is charged. Lua's plain `string.find`, Ruby's
  `rb_memsearch` and Dart's `indexOf` are not documented as linear. A
  heredoc delimiter is chosen by whoever writes the input, so a needle
  `a…ab` against a body `aaaa…` is the attack.
- **Fixed limits.** A `slice` longer than `SLICE_MAX`, or a needle longer
  than `SLICE_MAX`, is a scanner error, and the scanner's token becomes a
  deferred `LEX_ERROR`. These are numeric limits of their own. F10's caps
  bound only a grammar's size (F10 §5) and say nothing about input. The
  first draft capped needles at 256 units. That cap is gone: KMP stays
  linear for any needle length, a legal heredoc delimiter can be long, and
  a small cap would only push scanner authors towards re-reading slice
  comparisons.

There is no unbounded `indexOf`, regex search or iterator. A scanner that
wants one composes it from these methods, and pays for what it reads. F12's
"Bounded" rule for scanners means these limits.

### 7. What is not covered

- **Work inside one scan that does not move forward.** The meter bounds the
  *distance* an engine reads, not how often it reads the same units. On a
  backtracking engine (every M2 port) one scan can cost O(E^k) while only
  *E* is charged. Examples:
  - `[ \t]*[ \t]*x` on *n* spaces is O(n²) in one scan: two adjacent loops
    split the run in every possible way;
  - `(a+)+b` on `a…a` is exponential.

  **This gap is explicit and is not closed by F13's budget.** The layers
  that reduce it are lint L2, which is an error for skip patterns and
  `relex:` targets, and the optional meter-decides mode for flagged patterns
  (§ *Defense in depth*, L2). Rust's and Go's engines are linear-time, so
  these two ports do not have the gap.
- **Host code.** F04 `on-token` callbacks and pre- and post-tokenize hooks
  are language-package code, trusted like any other. F13 does not meter them.
- **Hand-written lexers** in language packages (for example the Perl
  TypeScript lexer) are outside the shared `lexer` package and outside this
  spec.

## Mechanisms: how a port measures *E*

### The contract

A port's mechanism must satisfy both:

1. **Soundness.** Either *E* covers every unit the engine inspected, or the
   engine was confined to a window of *E* units, so that it could not inspect
   more. In both cases `E ≥ R`.
2. **Identity.** For every grammar and every input, the token stream and the
   errors are exactly what the port produces today: leftmost-first
   semantics, the same anchoring, the same left context (`\b`, lookbehind,
   `^`).
3. **Anchored.** The engine tries a match **only at *p***: through an
   anchoring flag or API (sticky `y`, `matchAsPrefix`, `re.match`, Rust's
   anchored start state), or through a `\A(?:…)` / `^` prefix that means "the
   start of the searched text". An unanchored search that discards matches
   not starting at *p* tries every start position in the text it is given.
   That is O(E²) per scan inside a window, and O(n) per scan without one.
4. **Host cost O(1) + O(E + K).** Locating *p*, building the window and
   stepping the meter over it all cost O(1) plus O(E + K) in the port's
   index. This covers **every per-position access to the source**, not
   only scans: reading the current or next character while advancing,
   checking for whitespace and newlines, line and column bookkeeping, and
   each `ReadOnlyText` method for external scanners. Each costs O(1) per
   unit. Character-indexed access to a variable-width string, which is
   O(p), and copying the remainder of the source are both excluded.

A measurement taken with a cap (below) that reaches its cap **refuses**. Its
partial result is never used as a match result and is never cached.

**Today's ports and conditions 3 and 4.** Verified on `origin/main`:
- **Ruby** violates condition 3. It compiles `Regexp.new(defn.pattern)` with
  no anchor, runs `pattern.match(@source[@pos..])` and keeps the result only
  if `m.begin(0) == 0`. A failing pattern therefore searches the whole
  remainder for a later start, even on ordinary input. Ruby's PR A compiles
  every pattern as `\A(?:…)`. That gives identical tokens: a leftmost search
  that finds a match starting at 0 has found the leftmost-first match at 0,
  which is exactly what the anchored pattern finds, and an anchored failure
  is exactly the case Ruby discards today.
- **Python** violates condition 4 with `self._source[self._pos:]`, **Lua**
  with `self._source:sub(self._pos)`, and **Ruby** with `@source[@pos..]`,
  which is character-indexed. The windows below replace all three.
- **Ruby** also reads single characters with `@source[@pos]` while
  advancing and in its whitespace and newline checks. On non-ASCII UTF-8
  each read is O(p). Ruby's PR A moves every such access, its
  `ReadOnlyText` included, to the byte cursor (`getbyte`, and decoding one
  character at a byte offset) or to the code-point array.

### M1. Instrumented automaton (exact): Rust

The Rust lexer uses the `regex` crate, which is built on `regex-automata`.
Rust adds `regex-automata = "0.4"` as a direct dependency (it is already in
the dependency graph) and steps a lazy DFA by hand:

```text
dfa   = hybrid::dfa::DFA built from "^(?:P)", with the same syntax config as
        today's RegexBuilder (Unicode on, case_insensitive as today),
        MatchKind::LeftmostFirst, minimum_cache_clear_count(None) (never gives
        up), and a modest cache_capacity; one DFA and one Cache per pattern,
        built lazily
state = start_state(cache, anchored = Yes, no look-behind)   # matches today:
                                                             # the slice starts at p
for each byte b of text[p..]:
    state = next_state(cache, state, b);  E += 1
    if state.is_match(): last = position before b    # match states lag one byte
    if state.is_dead():  stop
    if state.is_quit():  fall back (below)
at end of input: state = next_eoi_state(...); if is_match: last = end
result = last (or no match);  E as counted
```

- **The DFA decides** the token (one pass, no double work), and *E* is
  exactly the bytes it stepped. `S(P)` comes from `regex-syntax`'s
  `Hir::properties().maximum_len()` plus one. `None`, or a value above
  `A_MAX`, means `A = 2`.
- **Identity.** `regex::Regex::find` on an anchored pattern reports the end
  of the leftmost-first match, which is the end the DFA's forward search
  finds. The equivalence tests (§ *Test obligations*, 3) check this on every
  corpus, with a differential fuzz test against `regex::find`. In test
  builds, each stepped result is also compared with `find`.
- **The fallback.** A pattern with a Unicode word boundary (`\b`) needs the
  lazy DFA built with `unicode_word_boundary(true)`, which makes it quit when
  it meets a non-ASCII byte. The repository's grammars use `\b` in a few
  patterns (C# preprocessor lines). On a quit:
  - Rust measures *E* with M2's meter, which never quits.
  - It then decides with `regex_automata::meta::Regex` on today's haystack,
    the slice `&source[p..]`, using
    `Input::new(slice).range(0..E).anchored(Anchored::Yes)`. The haystack
    stays today's slice, so `\b` at *p* still sees no previous character,
    exactly as today. Building the `Input` over the whole source instead
    would change that, because a range keeps the text around it visible to
    look-around.
  - **Until Rust has a meter** (rollout step 1 ships before the TypeScript
    meter exists), a quit charges `E = remaining` and decides on the
    unwindowed slice, as today. That is sound, but it can refuse a
    legitimate file with many quitting scans (`\b` before non-ASCII text in
    many preprocessor lines). The headroom test (obligation 6) watches for
    that, and Rust adopts the reference meter in a follow-up.
- **The cap.** The stepping loop stops when the overread already certain
  (`E ⊖ last ⊖ A` so far) exceeds the remaining budget, and refuses.

An alternative Rust could choose instead is to search a bounded window with
`regex_automata::Input::range`, which keeps the surrounding text visible to
look-around. That is M2's window lemma, and it still needs a sound *E* to
size the window. Stepping gives that number directly, so M1 is recommended.

### M2. The meter, then a window (any engine): TypeScript, Python, Ruby, Dart, Elixir, Lua

JavaScript's `RegExp`, Python's `re`, Ruby's Onigmo, PCRE (Elixir) and Lua's
`string.find` cannot report how far they read. For these engines, a small
repository-owned **meter** computes *E* from the pattern alone. The engine
then decides, but only over a window of *E* units. The meter never decides a
token, so identity holds by construction (see the window lemma below), not by
a proof of equivalence between two matchers.

**Engine profiles.** A meter is only as good as its knowledge of the engine.
The same pattern text means different things under different engines and
flags: `.` excludes `\n`, `\r`, U+2028 and U+2029 in JavaScript, only `\n`
in Python, and nothing under Dart's `dotAll: true` or in Lua. `$` is
end-only in JavaScript but "end or before a final newline" in Python. Each
port therefore defines one **engine profile**, and the profile and the
compile flags are inputs to the meter compiler and part of every meter
vector's key. The ports' settings, as verified on `origin/main`:

| Port | Engine and flags as compiled today | Unit (what *E* counts) | Index (how the window is cut) | Left context today |
|---|---|---|---|---|
| Rust | `regex`, `^(?:P)`, Unicode, `case_insensitive` per grammar | byte | byte | slice at *p* (`K = 0`) |
| Go | `regexp` / `matcher.go` | byte | byte | slice at *p* (`K = 0`) |
| TypeScript | `RegExp`, flags `y` (+ `i`); **no** `u`, **no** `m` | UTF-16 code unit | UTF-16 code unit | whole source, `lastIndex = p` |
| Dart | `RegExp(unicode: true, dotAll: true)`, `matchAsPrefix` | code point | UTF-16 code unit | whole source, offset *p* |
| Python | `re`, no flags; source lower-cased for case-insensitive grammars | code point | code point (`str` indexing is O(1)) | slice at *p* (`K = 0`) |
| Ruby | Onigmo; source `downcase`d for case-insensitive grammars | character | **byte** (`byteslice`), or a code-point array built once | slice at *p* (`K = 0`) |
| Elixir | PCRE via `Regex`, `\A` prefix, no `u` | byte | byte (`binary_part`) | slice at *p* (`K = 0`) |
| Lua | Lua patterns, `^` prefix, translated from the grammar | byte | byte | slice at *p* (`K = 0`; `%f` sees `\0` before it) |

When the unit and the index differ (Dart, Ruby), the meter steps one unit
at a time but also tracks the index. It reports *E* in units for charging,
and the window's end as an index, so the end always falls on a unit
boundary. In Dart a window never ends inside a surrogate pair: with
`unicode: true`, splitting `"😀😀"` there would make the engine see a lone
surrogate, and the string would fail to lex.

**The meter program.** grammar-tools compiles the exact pattern text the
engine receives into a small Thompson NFA, after any port-local rewriting
such as TS's `(?i:…)` lowering or Lua's translation into Lua patterns. The
compiler may **over-approximate** the pattern: accept more strings, keep more
threads alive. It must never under-approximate. Under M2, an
under-approximation makes the window too short, and that silently changes
tokens. A construct it models only approximately marks every thread that
passes through it as **inexact**. Every construct is modelled **per the
port's profile**:

| Construct | Meter |
|---|---|
| literal, concatenation, alternation, group, capture | exact |
| class, `.`, `\d` `\s` `\w` | exact, with the profile's definition (for example `.` under `dotAll`, JS `\s`, Python's Unicode `\w`); a class or escape the profile cannot evaluate exactly becomes **any unit** (inexact) |
| Unicode property `\p{…}` | exact with the host's Unicode tables. Otherwise **any unit** (inexact); "any non-ASCII unit" is wrong, because `\p{L}` contains ASCII. The profile decides what `\p` means at all: in TypeScript without `u` it is the letter `p` |
| greedy `*` `+` `?` `{m,n}` | exact; `{m,n}` with `n > 1024` becomes `{m,}` (inexact) |
| lazy `*?`, possessive, atomic groups | the same language, but **inexact**: the priority order differs |
| case-insensitive (`i` flag, `(?i:…)`) | per the profile's **folding kind** (table below). In every kind, a non-ASCII literal or class member without an exact orbit becomes a run of 1–3 units that accepts any unit (inexact) |
| `^` `$` `\A` `\z` `\Z` `\b` `\B` `\G` (Lua `%f`) | ε, inspecting **the units the profile says the assertion looks at**: for `$`, *q* in JavaScript, Rust, Go, Lua and Ruby (`$` in Ruby is end of line); *q* and *q + 1* in Python, PCRE, and Ruby's `\Z`; up to *q + 2* under PCRE's CRLF or ANY newline conventions. Inexact |
| lookahead `(?=X)` `(?!X)` | ε for the main thread, plus a side thread that runs `X` and only counts inspection; **inexact** |
| lookbehind | ε, with its static length added to the left context `K`; **inexact**. An unbounded lookbehind is opaque (below) |
| backreference | `[\s\S]*` (any continuation); **inexact** |
| Lua `%bxy` | a depth counter, exact |
| anything else | `[\s\S]*`; **inexact**, and lint L3 reports it |

**Case folding by profile.** Under `i`, an ASCII letter can match
non-ASCII characters. Unicode simple case folding puts `ſ` (U+017F) with
`s` and the Kelvin sign `K` (U+212A) with `k`. Python's Unicode
`IGNORECASE` also matches `i` with `İ` and `ı`. A meter that accepted only
the two ASCII cases would under-approximate. For example, a Dart
case-insensitive grammar today reads `ſelect` as one `[a-z]+` identifier.
A meter that stopped at `ſ` would cut the window to nothing, and the input
would lex differently. Each profile therefore names its folding kind,
checked on `origin/main` and on the hosts:

| Folding kind | Profiles | Meter rule |
|---|---|---|
| **none or ASCII-only** | TypeScript (`i` without `u`: ES canonicalization never maps a non-ASCII character to ASCII, and `/[a-z]+/i` does not match `ſ`); Elixir (PCRE without UTF); Lua (the translation drops `(?i:…)`); Python and Ruby grammar-wide case-insensitivity (the source is lower-cased and no flag is set) | ASCII letters: both cases, exact |
| **Unicode simple folding** | Dart (`unicode: true, caseSensitive: false`; grammars with `case_sensitive: false`, e.g. cobol, dartmouth_basic, excel, dot, flow_matic); Python inline `(?i:…)` (mermaid `er`, `requirement`); the Rust and Go meters if used | each letter matches its whole **fold orbit**, taken from a per-profile table (e.g. `s`: `s S ſ`; `k`: `k K K`; Python's `i`: `i I İ ı`). Exact if the table is complete; otherwise the letter also accepts any non-ASCII unit, inexact |
| **full (multi-character) folding** | Ruby inline `(?i:…)`: Onigmo matches `ß` with `ss`, `(?i:ßß)` with `ssss`, and folds ASCII letter pairs onto single ligatures: `(?i:fi)[a-z]*` matches all of `ﬁx`, and `ff`, `fl` and `st` match `ﬀ`, `ﬂ` and `ﬆ` (all checked with Ruby 3.3.6) | the simple-folding rule, plus: **every ASCII letter also accepts any non-ASCII unit**; every unit may also be skipped, absorbed by a neighbour's multi-character fold (`f` then `i` both consumed by one `ﬁ`); a non-ASCII literal becomes a run of 1–3 units that accepts any unit. Inexact |

The orbit table is data that the meter compiler ships per profile. The
table must not be guessed. A test in each port enumerates every code point
against each ASCII letter, with the host engine under the profile's flags,
and fails if the table differs from what the engine matches. That test is
how a host's Unicode upgrade is noticed. Taking orbits from the table keeps
the meter exact. Using "accept any non-ASCII unit" for every letter would
also be sound, but it overcharges: an identifier thread would run on
through any non-ASCII text that follows it.

**Size limit.** A meter program over `METER_MAX = 65 536` instructions is a
grammar compile error, never a fallback. Large counted repetitions are
already folded into loops above. A grammar that still hits the limit is
rewritten.

**The run.** A Pike-VM simulation over the units of `text[p..]`, with
threads in leftmost-first priority order. When an **exact** thread reaches
`Match`, every thread of lower priority is dropped, which is what a
leftmost-first engine does. An **inexact** match drops nothing. The run ends
when no thread is alive or at end of input. *E* is the furthest inspected
position, minus *p*, plus one. A side thread for a lookahead counts toward
*E* but never matches.

**Why the meter is sound (`E ≥ R`).** Once every thread is dead or dropped,
the result can no longer change. A dead thread cannot match, because the
meter's language contains the pattern's. A thread dropped because an exact
match of higher priority exists can never win against that match. Inexact
matches drop nothing, so an approximation cannot hide a live thread. Every
position from which a continuation could still change the result therefore
lies before the run's end, and so `R ≤ E`. The argument holds only if every
row of the table above really over-approximates under the port's profile,
which is why the profile is an input and the vectors (obligation 5) test it
per profile. For patterns without inexact constructs, the Pike VM's threads
are exactly the paths a backtracking engine explores until it finds the
leftmost-first winner. *E* then equals *R* up to the inspected stop unit,
so the meter does not overcharge ordinary patterns.

**The window lemma (identity).** The lexer runs the engine on a window as if
the text ended at `p + E`:

```text
start  = max(0, p − K)                       # never negative
end    = index of p + E, rounded up to a unit boundary
window = text[start, end)                    # in the port's index
engine anchored at  p − start  inside the window
```

*K* is the **left context** the pattern needs. In ports that today match on
a slice starting at *p* (Rust, Go, Python, Ruby, Elixir, Lua), `K = 0`
always: the window then starts exactly where today's slice does, and every
left-looking assertion behaves as it does today. In ports that match in the
whole source at an offset (TypeScript, Dart), *K* is a **sum**:

```text
K = LB + (1 if the pattern contains any of ^  \A  \G  \b  \B, else 0)
LB = the longest lookbehind (0 if none)
```

- A left-looking assertion can sit at the far end of a lookbehind, so it
  needs one unit beyond the lookbehind's reach. With TypeScript's
  `(?<=^a)b` at `p = 5`, taking the maximum would give `K = 1` and
  `start = 4`: `^` would then be true at window index 0, wrongly. The sum
  gives `K = 2` and `start = 3`, and `^` stays false.
- A port may compute *K* more tightly, per assertion position, as long as
  the vectors pass.
- In Dart a unit can be two indices, so *K* counts code points and `start`
  is rounded down to a code-point boundary.
- Why `^` needs 1: in TypeScript (no `m` flag), `^` means offset 0 of the
  string. With `K = 0`, every window would start at *p*, and a shebang
  pattern `^#!.*` would match in the middle of a file. With `K ≥ 1` and
  `start = max(0, p − K)`, the window starts at 0 exactly when the source
  does.
- Why `max(0, …)`: at `p = 0`, `p − K` is negative. JavaScript's
  `slice(-1, E)` counts from the end and returns `""`, which would break a
  pattern such as `/#\s*if\b[^\n]*/` on the first line of a file. Dart's
  `substring(-1)` throws a `RangeError`.

The engine's result on the window equals its result on the full text. On
the right, by the definition of *R*, every text that agrees with
`t[p, p + R)` gives the same result. The window is one such text, because
`R ≤ E`, and *E* includes the units every assertion looks at: a Python `$`
looks one unit further, so the window does too. On the left, the window
keeps exactly the context the port gives the engine today.

The window also confines engine-internal prescans, which the thread model
does not see. PCRE's required-character search and similar literal prescans
can read past the threads; inside a window they read at most *E* units, so
*E* bounds the engine's total reading too. A lookbehind of unbounded length
(JavaScript allows one) would need `K = p`, which means copying the whole
prefix on every scan. The meter compiler treats such a lookbehind as opaque,
and lint L3 reports it.

**Windows by host.** Each recipe costs O(1) to locate plus O(E + K) to build
(condition 4):
- **Python:** `source[p : p + E]` replaces today's copy of the whole
  remainder. Python must **not** switch to `pattern.match(source, p, …)`,
  because that changes what `^` and lookbehind see at *p*.
- **Ruby:** the lexer keeps a byte cursor next to its character position,
  and the window is `source.byteslice(pb, eb − pb)`, where the meter
  supplies the byte end `eb`. A code-point array built once is an
  acceptable alternative. Character-indexed `source[p, E]` is not, because
  it is O(p) on non-ASCII UTF-8.
- **Elixir:** `binary_part(source, p, E)`, a sub-binary (O(1)).
- **Lua:** `self._source:sub(p, p + E − 1)`, then the existing `^`-anchored
  `find`. The window starts at *p* exactly as today's
  `self._source:sub(self._pos)` does, so `%f` still sees `\0` before it. Lua
  must **not** switch to `find(source, pat, p)`, because `%f` would then see
  the real previous byte.
- **TypeScript:** `source.slice(start, end)` with `lastIndex = p − start`.
- **Dart:** `source.substring(start, end)` and
  `matchAsPrefix(window, p − start)`.

**The static shortcut.** If `S(P) ≤ A_MAX` (a finite language with a small
bound), *E* is bounded by `S(P) = A(P)` without running the meter, and
`O = 0` by definition. The window is `min(S(P), remaining)`, plus the left
context. Operators, punctuation and literal keywords, the majority of
patterns, take this path. Every other pattern runs the meter: open-ended
patterns such as identifiers, numbers, strings and comments, and finite
patterns with a large bound.

**The cap.** The meter stops and refuses once the overread already certain
(furthest inspected position ⊖ last position any thread matched ⊖ *A*)
exceeds the remaining lexer budget. The engine is never started on a scan
that would breach the budget.

**Cost.** One extra linear pass for open-ended patterns, O(pattern size) per
unit. Each port records its lexer's throughput on the ES2025 and ts5.8
corpora before and after in its PR. A Pike VM over a token pattern is cheap
next to host regex setup, but the number is measured, not assumed.

### M3. Host-reported reading (exact, host-specific): Go

- Go's **straight-line matchers** (`go/lexer/matcher.go`) already decide
  byte by byte, and their identity with `regexp` is proved by their
  FIRST/FOLLOW conditions. *E* is where they stopped.
- For patterns that fall back to `regexp`, Go calls
  `(*Regexp).FindReaderIndex` with an `io.RuneReader` over `text[p..]` that
  counts the bytes it hands out. *E* is that count: the engine cannot have
  examined text it never pulled. The compiled program and its leftmost-first
  semantics are the same as `FindStringIndex`. The cap: past the remaining
  budget, the reader reports end of input and the lexer **refuses**; it does
  not use the result. If the reader path (Pike VM or one-pass) proves too
  slow, Go may use M2 instead, and the contract is unchanged.

### Options considered and rejected as the required mechanism

- **Doubling a window and retrying when the match touches its edge.** This
  is unsound under leftmost-first semantics, so it would change tokens. With
  `ab*c|a` on `abbbb…bc`, a window that ends inside the `b`s returns `a`, a
  match that ends far from the edge, while the full text gives the whole
  run. With `a[^!]*!` and the `!` past the window, the window returns no
  match while the full text has one. A sound retry test needs to know
  whether any engine thread was still alive at the edge. A black-box engine
  cannot report that, and the meter is what supplies it. So windows appear
  above only after the meter.
- **Charging the whole remaining length for every scan of an open-ended
  pattern.** This is sound, but it charges every string literal for the rest
  of the file, so ordinary code would be quadratic in *charges* and refused.
- **A failure memo ("P failed at p, reading to q, so it fails at every p′
  in (p, q)").** This is false in general: a scan from *p′* starts in a
  different state.
- **Replacing the host engines with a repository matcher everywhere.** That
  would make identity a proof obligation for every construct, Unicode rule
  and flag in nine ports. Go's `matcher.go` shows the right scope for this
  idea: an opt-in subset with a proof, and the host engine for everything
  else. A port may later let the meter decide for exact patterns, under the
  same equivalence tests. This spec does not require it.

### By port

| Port | Engine | Mechanism | Notes |
|---|---|---|---|
| Rust | `regex` / `regex-automata` | M1; the meter for DFA quits | already has the scan cache (2b) |
| TypeScript | `RegExp` (sticky) | M2 | the reference meter implementation; scan cache per #21941 |
| Go | `matcher.go`, `regexp` | M3 (or M2) | |
| Python | `re` | M2 | reads `.tokens` at runtime, so the meter compiles at load; the window replaces the per-scan copy of the remainder |
| Ruby | Onigmo | M2 | PR A first anchors every pattern with `\A(?:…)` and moves to byte offsets (conditions 3 and 4); the compiler drops transitions until its ports-track lexer PR (F12) |
| Dart | `RegExp` (`unicode`, `dotAll`) | M2 | the window's index is UTF-16 and its unit the code point; conformance tests pin source hashes |
| Lua | Lua patterns (translated) | M2 over the *translated* pattern | the meter models `%b` and `%f`; the window replaces the per-scan copy of the remainder |
| Elixir | PCRE via `Regex` | M2, sub-binary windows | the window matters most here (prescans) |
| Perl | — | not applicable | no grammar-driven lexer (F12 survey); applies when one exists |

## Defense in depth: grammar-level layers

None of these layers is required for safety, because the budget is. Each one
catches a hazard earlier, explains it better, or covers a gap in the budget.
Each is assumed to be defeatable on its own.

### L1. The scan-hazard lint (grammar-tools)

From the meter program, grammar-tools reports a **self-overlapping unbounded
scan**: a loop that is not in tail position (the pattern can fail after it)
and whose class or branches can contain the pattern's first unit. A failed
scan of such a pattern can read past later start positions of the same
pattern, which is the quadratic shape.

| Pattern | Hazard? | Why |
|---|---|---|
| `/\*([^*]\|\*[^/])*\*/` | yes | the loop admits `/` and `*` |
| `x[x ]*!` | yes | the loop admits `x` |
| a template closer `\}(…)*\$\{` | yes | the loop admits `}` |
| `"[a-z]*"` | no | the loop never admits `"` |
| `[a-z_][a-z0-9_]*` | no | the loop is in tail position |
| `/\*[\s\S]{0,65535}?\*/` | yes | a bound above `A_MAX` counts as a loop (it gets `A = 2`, as in *Definitions*) |

- **Severity.** A warning by default. It is raised to an error for a pattern
  in an F10 region group (F10 already says such patterns should begin with
  the closing bracket) and for a pattern in a `relex:` target mode that has
  no `# scan-hazard: accepted <reason>` comment on its line. The lint
  never decides a token.
- **Inventory.** Each port's grammar-tools tests pin the hazard list of
  every grammar in the repository. A new hazard therefore appears in review
  as a diff, and it is not lost in warning output.
- **Large bounds.** A counted repetition with a bound above `A_MAX` (for
  example `{0,65535}`) is reported like a loop. It gets no free allowance
  (*Definitions*).
- **What defeats it.** It is a sufficient pattern, not a proof. Hazards that
  come from combining two patterns, or from transitions, escape it. The
  budget does not depend on it.

### L2. The backtracking lint

Backtracking engines (every M2 port) can spend far more than *E* inside one
scan (§ *Cost model* 7). L2 runs an **ambiguity analysis** on the meter's
NFA, using the standard criteria for regex ambiguity:
- **EDA, exponential degree of ambiguity:** a state with two distinct
  cycles on the same string, as in `(x+)+`, `(a|a)*` or `(\w+\s?)*`.
  Exponential time.
- **IDA, infinite polynomial degree:** two loops that can consume the same
  run and are linked by a path that can consume it too. Overlapping
  adjacent loops such as `[ \t]*[ \t]*x`, or `\d+\d*\.` are the common case.
  O(E^k) time.

Severity, in order of precedence:
1. **A finding listed in the pinned L2 inventory is a warning.** The
   inventory is taken once, when a port's grammar-tools first ships L2.
   Each entry is keyed on four things:
   - the grammar file;
   - the rule name;
   - a hash of the exact pattern text;
   - the position kind: token, skip, `relex:` target or region.

   Each entry names a tracked issue. A change to any part of the key makes
   the finding new, so editing a listed pattern, moving it into a skip
   section or renaming it puts it under rule 2. When the issue is
   resolved, the entry is deleted, and from then on rule 2 applies to that
   pattern.
2. **Every other finding is an error**, wherever it is: a new grammar, a
   new or changed pattern in an existing grammar, and any skip pattern,
   `relex:` target or F10 region pattern that is not in the inventory.

Why this order is sound:
- The inventory is closed, and this is checked mechanically. A CI check
  compares the inventory file with its version on `origin/main` and fails
  if any key was added. Deletions pass. So the set of tolerated findings
  can only shrink, and that does not depend on review noticing. The one
  exception is the PR that creates the inventory, which has no
  `origin/main` version to compare against. That PR is reviewed as such
  and lists its entries.
- Making the existing ones errors at once would block every port's
  grammar-tools PR on rewriting patterns in unrelated languages.
- The patterns tried at the most positions (skip, `relex:` targets,
  regions) are fixed first. The inventory lists them first, and rollout
  step 5 handles them together with the R1 companions.

The first draft listed "error for skip patterns" and "warning for existing
grammars" as equals. An existing skip pattern fell under both rules; rule 1
now decides it.

**Optional mitigation: the meter decides.** For a pattern L2 flags whose
meter program is entirely exact, a port may let the meter's leftmost-first
Pike VM decide the token instead of the engine. That is linear time and the
same result for the regular subset. This mode is enabled per pattern, only
behind the equivalence tests (obligation 3), and only after a vector set
covers the pattern.

**Residual gap.** A super-linear pattern that L2 misses, or one that is only
warned about, still costs O(E^k) per scan, uncharged. F13 does not claim to
close that gap.

### L3. The opaque-meter lint

A pattern whose meter falls back to `[\s\S]*` would be charged to the end of
the input on every scan, so ordinary code using it would be refused. The lint
is an error for the repository's grammars, apart from a pinned allowlist.
This keeps the meter's coverage of real syntax visible.

### R1. A companion for unterminated constructs (#21925 option A)

For a hazard pattern such as a block comment, a grammar may add a
lower-priority companion that consumes the unterminated case to the end of
the input, together with F10's existing `refuse` action:

```text
UNTERMINATED_BLOCK_COMMENT = /\/\*[\s\S]*/       # first token pattern that can start with "/"
...
skip:
  BLOCK_COMMENT = /\/\*([^*]|\*[^\/])*\*\//
transitions:
  on UNTERMINATED_BLOCK_COMMENT -> refuse
```

The original stays a skip pattern. The companion is an ordinary token,
because transitions fire only on emitted tokens.

- **Effect.** `tokenize()` stops at the first unterminated opener with a
  clear error, after one linear read. On the incremental path, F12's deferred
  error fails the parse if the parser reaches it.
- **Correctness conditions.**
  - The companion must be tried before any other pattern, in every group
    where the original applies, that can match a prefix of the opener (here
    `SLASH`, `SLASH_EQUALS`, a regex literal).
  - It must match only where the original fails. Because skip patterns are
    tried first, it is reached only when `BLOCK_COMMENT` failed. At that
    point every text it matches is an unterminated comment.
  - Token streams for inputs without the construct are unchanged.
- **This is a grammar change.** An input with an unterminated construct
  previously lexed as junk tokens and now fails. Each such change is
  reviewed per grammar. Its corpus token streams must not change, and it
  needs a fixture for the refusal.
- **What it does not fix.** F12 peeks, as explained above.

### R2. Body modes for new grammars

New grammars can lex a delimited body in a mode instead of one pattern: an
opener that pushes a group, bulk body tokens, a closer that pops it. That is
the technique `xml.tokens` already uses. No pattern then reads without bound
and fails. It changes the token stream (the body becomes several tokens), so
it is not a retrofit for existing grammars.

### F10 regions for #21933

Rust's template-substitution special case moves to F10's bracket-scoped
regions, as #21933 and F10's rollout already plan. The region rule bounds
the unmatched-`}` case to one failed scan per frame. The F13 budget backs it
up until the move lands.

### How the layers stack

| Layer | Catches | Defeated by | Depends on |
|---|---|---|---|
| Lexer overread budget | any scan that reads far and fails, on any path | an unsound meter or an unmetered call site | the meter or automaton count |
| F12 work budget (new term) | the same, plus everything else in re-reading | — (the old floor remains) | the lexer's counter |
| Metered-entry-point test | engine calls that bypass the meter | a new call site the test does not see | the port's test |
| Cross-port meter vectors (below) | meter bugs in a port | a bug shared by every port | the Rust M1 counts as an independent check |
| L1, L2, L3 lints | hazards at grammar-review time | hazards built from combinations | the meter compiler (shared with the budget; see decision 2) |
| R1, R2, regions | specific grammar hazards, with better errors | F12 peeks (R1) | the grammar |

The meter compiler is a dependency shared by the budget and the lints, so a
bug in it weakens both. The independent check is Rust: M1 counts with the
DFA and never uses a meter, and the meter vectors must agree with it (test
obligation 5).

## Test obligations (every port)

Shared-package tests use toy grammars. Grammar-specific regressions live in
the language packages. Counts come before clocks, as the lesson "A
growth-ratio perf test needs timing increments well above the fixed per-run
cost" recommends.

1. **The reproducers, as work-counter tests.** Each port builds each
   shape at two sizes, *k* and *4k*, and asserts both of the following:
   - the lexer refuses with `lexer scan budget exceeded` (or the F12 lazy
     parse fails with the lexer failure);
   - the overread counter at refusal is at most the budget plus one scan.

   The shapes:
   - `"a/*" × k` with a block-comment skip pattern (#21925);
   - a region opener followed by `}` × k, on a toy grammar with an F10
     region, or with the template override where it still exists (#21933);
   - the #21944 grammar `X = /x/`, `skip: WS = /[ ]+/`,
     `group m: W = /x[x ]*!/, T = /t/`, `relex: T from X in mode m`,
     `s = { T | X } ;` on `"x " × k`;
   - the #21941 grammar (`QS = /"[a-z]*"/`, `Q = /"/`, …) with the long
     run;
   - the reading-cache charge: reusing a reading costs `1 + len`;
   - a polynomial-backtracking pattern from L2's examples
     (`[ \t]*[ \t]*x` as a skip pattern): grammar-tools rejects it with
     L2's error. This is not a budget test, because the budget does not
     cover this gap (§ *Cost model* 7).

   Static checks in the same suite:
   - **every compiled pattern is anchored** (contract condition 3): for each
     pattern of each grammar, the port's compiled form either uses an
     anchoring flag or API, or begins with its anchoring prefix. Ruby's
     unanchored `Regexp.new` fails this check today;
   - the budget constants are validated: `Infinity`, `NaN`, negative,
     non-integer and over-maximum values are each rejected at construction.
2. **Timing tests.** Two kinds:
   - **Reproducers.** The time until refusal at *4k*, divided by the time
     at *k*, must be below 8 (quadratic gives 16). Each size takes the best
     of several passes, with *k* large enough that the n-dependent time is
     at least ten times the fixed setup. There is also a generous absolute
     ceiling: refusal within 1 s at 1 MB in release builds.
   - **Large benign input.** A real corpus file repeated to about 1 MB
     (and one with non-ASCII text), lexed at two sizes. The same ratio
     bound applies to the full `tokenize()`. This catches host costs that
     are O(n) per scan and never show up as overread: a copy of the
     remainder, character-indexed slicing, an unanchored search. A counting
     variant asserts that the units the host slices or copies per scan are
     O(E + K).
3. **Equivalence.** For every grammar the port tests, and every fixture
   source of every language package that uses the shared lexer, the port
   compares its output with F13 on against a test-only legacy mode (no
   meter, no window, no budget). Token streams and errors must be identical,
   for `tokenize()` and for the incremental path. Rust adds a differential
   fuzz test of stepped DFA against `regex::find`, over every pattern of
   every grammar on random and corpus-derived text.
4. **Negative controls.**
   - With a test-only meter that reports `E = m` (no overread), each
     reproducer in obligation 1 is **not** refused, and its overread stays
     0. This proves the tests detect the flaw.
   - The bounded variants (`W = /x!/`, a terminated comment, matched braces)
     are not refused, and their overread stays at 0 or near it.
   - The `restore` laundering test: snapshot, lex, restore, lex again. The
     counter must not go backwards.
   - Calling the engine directly from a test-only call site makes the
     metered-entry-point test fail.
   - **No off switch:** using only the public API (no test-only module),
     no constructor option, `ScanBudget` value or grant stops `"a/*" × k`
     from being refused. A `ScanBudgetGrant` created under `code/packages/`
     fails the grant check.
   - **Sticky refusal:** after a refusal, restoring a snapshot taken before
     it and lexing again refuses again, with no new scan (the engine-call
     count stays unchanged).
   - **External scanners:** a toy scanner that runs a failing `find` to the
     end of the text and claims nothing is charged the full distance. A
     scanner using only `unitAt` is charged exactly the units it read.
   - **Re-reading scanner:** a toy heredoc scanner loops `find("\n")` and
     `slice(i, i + L)` against an `L`-unit delimiter, over *n* units of
     short lines with no terminator. Its charge must be at least
     `(n / 2) × L` (the per-call sum), or the lexer must refuse it.
     Charging only the furthest offset (about *n*) must make this test
     fail, as a negative control on the control.
   - **Worst-case needle:** `find` with needle `a^4095 b` over a body of
     `a × 1 MB` finishes in time linear in the body. The test counts
     comparisons and checks them against `c × (distance + len(needle))`.
     It fails when a naive search is swapped in, which proves it can
     detect one. A needle or a slice longer than `SLICE_MAX` is refused.
   - **`lower()` validation:** `lower(NaN, …)`, `lower(Infinity, …)`,
     `lower(-1, …)` and a non-integer are each rejected. In every argument
     position, none of them leaves a budget that fails to refuse
     `"a/*" × k`.
5. **Meter vectors.** A shared vector file of
   `(profile, flags, pattern, text, p, E, m, window start, window end)`
   records lives beside the grammars; the first implementing PR fixes its
   path. The engine profile and the flags are part of each vector's key.
   Every M2 port reproduces every vector for its own profile exactly, and
   for each vector its engine gives the same result on the window as on
   the full text. The vectors must cover at least:
   - `p = 0` and `p = 1`, for patterns using `^`, `\b` and lookbehind (the
     left edge, `start = max(0, p − K)`);
   - `$` and `\Z` before a final newline: Python `[a-z]+$` on `abc⏎x` and
     on `abc⏎`, and the PCRE equivalents;
   - `.` under each profile: `\r`, U+2028 and `\n` in JavaScript; Dart
     with `dotAll`; Lua's any-byte `.`;
   - case-insensitive matching: ASCII; a non-ASCII literal; `ß` against
     `ss`, `ss` against `ß`, `(?i:ßß)` against `ssss`, and `(?i:fi)[a-z]*`
     against `ﬁx!`, where the meter must give `E ≥ 3` and the engine
     `m = 2` (Ruby: all match, as checked with Ruby 3.3.6; each Ruby PR
     re-checks its Ruby version);
   - simple-folding orbits, for Dart and Python inline `(?i:…)`: `ſ`, `K`
     (U+212A) and `İ` / `ı` against `[a-z]`, `s`, `k` and `i` under `i`;
     `[a-z]+` on `ſelect` must give one token of 6 units. The same inputs
     under TypeScript's `i` (no `u`) must not fold;
   - the left edge with a lookbehind: TypeScript `(?<=^a)b` at `p = 5` (no
     match) and at `p = 1` (match), so a vector has `p ≥ K + 1`;
   - `\p{L}` on ASCII text, and on TypeScript (no `u`), where it is a
     literal;
   - astral characters: `"[^"]*"` on `"😀😀"` in Dart (the window must not
     split a surrogate pair) and in TypeScript;
   - a large counted repetition (`{0,65535}`) and a meter program over the
     size limit, which must be a compile error.

   Rust runs the reference meter next to M1 on every corpus scan and checks
   `E_meter ≥ E_dfa − 1`. Rust runs the
   reference meter next to M1 on every corpus scan and checks
   `E_meter ≥ E_dfa − 1`. The one unit of slack is for the DFA's one-byte
   match delay and end-of-input step. A larger gap means one of the two is
   unsound, and it is investigated, not tolerated.
6. **Headroom.** Over every grammar's corpus, in `tokenize()` and in lazy
   mode, each port records `overread / (16 n + 2^20)` and asserts that it is
   at most ¼. A grammar that breaks this is a finding to fix in the grammar
   or the constants. The limit is not raised silently.
7. **Lint inventories.** L1, L2 and L3 lists are pinned per grammar. A test
   fails when a hazard is added or removed, so the change shows up in review. For L2, the
   inventory file is keyed as described under L2. The CI check that fails
   on any key added relative to `origin/main` runs in every port.

## Rollout

Each step is one PR in one port, under about 1,500 lines.

0. **This spec**, with the F12 §7 pointer.
1. **Rust lexer and parser** (closes #21944 for Rust; backs up #21933): M1
   stepping, the overread counter and lexer budget, scan-cache entries that
   store *O*, the token-source charge, the `1 + len` reading reuse, and
   obligations 1–4 and 6. Rust goes first because it has the scan cache, an
   exact mechanism needing no meter, and the issue's reproducer (decision
   4). Its counts then serve as the independent check for every meter.
   Until Rust adopts the reference meter (a follow-up after step 2), a DFA
   quit charges `E = remaining` (M1, *The fallback*). That is conservative,
   and the headroom test records whether any grammar hits it.
2. **TypeScript grammar-tools**: the meter compiler (the reference),
   L1–L3 with inventories, and the vector file.
3. **TypeScript lexer and parser**: M2, the budget, the scan cache (#21941's
   follow-up), the token-source charge, and obligations 1–6.
4. **Every other port, in two PRs each:**
   - **PR A, the lexer** (meter or M3, counter, budget, obligations 1–6 for
     `tokenize()`). It does not depend on F12, because #21925 affects every
     port today, so it can land before the port's F12 work. Ruby's PR A
     begins with anchoring and byte offsets, and Python's and Lua's with
     their windows (contract conditions 3 and 4), because those host costs
     exist today even on benign input.
   - **PR B, the F12 part** (scan-cache *O*, token-source charge, reading
     reuse). It is folded into the port's F12 ports-track T1 and T2 PRs, or
     follows them if they have already landed.
5. **Grammars, as defense in depth.** The R1 companions for the hazards L1
   flags in skip patterns (#21925), and the F10 region move for templates
   (#21933, F10 rollout step 4). Each lands after the budget in every port
   that compiles that grammar, so its regression tests can show both layers.

**How this relates to F12's ports rule.** F12 Decision 3 says the shared
`ts5.8` grammar gains `relex:` (T3b) only after every port with a
grammar-driven TypeScript consumer implements re-reading in full. F13 makes
PR A and PR B part of "in full". T3b therefore waits for both in each such
port, and for steps 1–3 in TypeScript and Rust. PR A does not wait for
anything: it fixes `tokenize()`, which is exposed in every port now.

## What changes for existing pieces

| Piece | After F13 |
|---|---|
| F12 §7 | Points here. Re-reading cost includes overread, and the lexer has its own budget |
| F12 `ResumableLexer` / the TS lexer contract | Gains `overread()`; the token source adds its delta to each charge |
| F12 reading cache | Reuse costs `1 + len(token.value)` |
| F12 scan cache (Rust; TS by #21941) | Entries store *O*; a miss charges it, a hit does not |
| F12 external scanners | `ReadOnlyText` records the furthest offset read; that is *E* |
| F10 caps | Unchanged; they bound grammar size, F13 bounds input work |
| F10 regions | Unchanged; their per-frame bound is backed up by the budget |
| `tokenize()` in every port | Gains the overread budget; refuses with `lexer scan budget exceeded` |
| Ruby lexer | Anchors every pattern with `\A(?:…)`, and slices by byte offset |
| Python and Lua lexers | Slice a window instead of copying the remainder on every scan |
| grammar-tools in every port | Gain the meter compiler (M2 ports) and lints L1–L3 |

## Decisions (owner, 2026-12-18)

These were open questions in the first draft. The owner chose the
recommended answer to each:

1. **The `tokenize()` budget is on by default for every grammar, with no
   off switch.** Only the application boundary may raise the limits, and
   only up to the hard maximums. Libraries may only lower them
   (*Cost model* 3). Nothing may disable the budget. The headroom test
   (obligation 6) keeps legitimate corpora at or below a quarter of it.
2. **Each port's grammar-tools build its own meter programs.** Python reads
   `.tokens` at runtime and every port already compiles its own grammars.
   The shared meter vectors (obligation 5) keep the per-port compilers
   consistent with Rust's exact counts. No single generator, and no extra
   set of hash pins.
3. **R1 companions go into the shared ES, TS and other C-family grammars
   after the budgets land** in every port that consumes them, with
   per-grammar review. They are defense in depth, not required for safety.
4. **Rust first.** F13 reverses F12's TypeScript-first order: Rust ships
   step 1 (*Rollout*) first, so the TypeScript meter is cross-checked
   against exact counts from the start.

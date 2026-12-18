# F13 — Lexer scan cost: charging what a scan examines

**Status:** proposed 2026-12-18. Specification only; nothing is built.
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

- **Unit.** The unit a port's engine steps over: a UTF-8 byte (Rust, Go), a
  UTF-16 code unit (TypeScript, and Dart without the `u` flag), or a code
  point (Python, and engines in Unicode mode). Every count and budget below
  is in the port's own unit, and `n` is the source length in that unit.
  Ports differ by at most a factor of 4, which matters for no limit below.
- **Scan.** One attempt to match one pattern *P*, anchored at offset *p*, in
  the context the port gives it today. A pattern whose E1 position guard
  fails is not scanned and costs nothing.
- **Inspect.** A scan inspects position *q* if the matcher compares the unit
  at *q* against something: a literal, a class, or a test for end of input.
  The units a zero-width assertion looks at count as inspected too: `\b` at
  *q* looks at *q − 1* and *q*, and `$` at *q* looks at *q*. Lookahead and
  lookbehind bodies are inspected like any other text.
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
- **Allowance `A(P)`**: `2` if *P* can match strings of unbounded length.
  Otherwise, `A(P)` is the static bound on what a scan of *P* can inspect:
  its longest match plus one, plus its lookahead's longest reach.
- **Overread `O = max(0, E − m − A(P))`**: what the scan examined beyond its
  token and a small constant.

Worked examples (`·` marks end of input):

| Pattern | Text at *p* | *m* | *E* | *O* | Note |
|---|---|---|---|---|---|
| `[a-z]+` | `abc!` | 3 | 4 | 0 | inspects `!` to stop |
| `"[a-z]*"` | `"aaaa!` | 0 | 6 | 4 | fails at `!` |
| `/\*([^*]\|\*[^/])*\*/` | `/* abc·` | 0 | 6 | 4 | reads to EOF |
| `ab*c\|a` | `abbbx` | 1 | 5 | 2 | the first alternative reads ahead, fails, then `a` wins |
| `x[x ]*!` | `x x x·` | 0 | 5 | 3 | the #21944 reproducer, per attempt |
| `"instanceof"` | `in(` | 0 | 3 | 0 | finite: `A = 11` |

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

The constants are injected through the lexer's constructor options (CLAUDE.md
§16). A caller can lower or raise them, but cannot switch the budget off.
`n` is known before the first scan, so the limit does not grow as the input
is read.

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
- **Without a scan cache**, a port's repeated scans are charged on every
  repetition and the budget refuses the input. So the cache is a
  performance feature, not a safety requirement. The TS follow-up of #21941
  is still recommended, so that legitimate re-reading stays cheap.

### 6. External scanners (F12)

The lexer gives an external scanner a `ReadOnlyText`. Under F13 that view
records the furthest offset it was asked for, and this furthest offset is the
scanner's *E*. The measurement is exact by construction, whatever the
scanner's code does, and a scanner cannot under-report. *O* uses
`A = 2` and the returned length as *m*. F12's "Bounded" rule (one call reads
at most the F10 caps) stays as a separate per-call limit.

### 7. What is not covered

- **Work inside one scan that does not move forward.** A backtracking engine
  can take exponential time within *E* units (`(a+)+b`). The meter bounds the
  *distance* an engine reads, not how often it reads the same units. Lint L2
  is the layer for this (§ *Defense in depth*).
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

A measurement taken with a cap (below) that reaches its cap **refuses**. Its
partial result is never used as a match result.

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
  exactly the bytes it stepped. `A(P)` comes from `regex-syntax`'s
  `Hir::properties().maximum_len()` (`None` means unbounded, so `A = 2`).
- **Identity.** `regex::Regex::find` on an anchored pattern reports the end
  of the leftmost-first match, which is the end the DFA's forward search
  finds. The equivalence tests (§ *Test obligations*, 3) check this on every
  corpus, with a differential fuzz test against `regex::find`. In test
  builds, each stepped result is also compared with `find`.
- **The fallback.** A pattern with a Unicode word boundary (`\b`) needs the
  lazy DFA built with `unicode_word_boundary(true)`, which makes it quit when
  it meets a non-ASCII byte. The repository's grammars use `\b` in a few
  patterns (C# preprocessor lines). On a quit, Rust decides with
  `regex::find` and measures with M2's meter, which never quits.
- **The cap.** The stepping loop stops when the overread already certain
  (`E − last − A` so far) exceeds the remaining budget, and refuses.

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

**The meter program.** grammar-tools compiles the exact pattern text the
engine receives into a small Thompson NFA, after any port-local rewriting
such as TS's `(?i:…)` lowering or Lua's translation into Lua patterns. The
compiler may **over-approximate** the pattern: accept more strings, keep more
threads alive. It must never under-approximate. A construct it models only
approximately marks every thread that passes through it as **inexact**.

| Construct | Meter |
|---|---|
| literal, class, `.`, concatenation, alternation, group, capture | exact |
| greedy `*` `+` `?` `{m,n}` | exact; `{m,n}` with `n > 1024` becomes `{m,}` (inexact) |
| lazy `*?`, possessive, atomic groups | the same language, but **inexact**: the priority order differs |
| case-insensitive matching, Unicode properties, classes the port cannot evaluate exactly | over-approximated (case-fold everything; an unknown property becomes "any non-ASCII unit"); **inexact** |
| `^` `$` `\A` `\z` `\b` `\B` (Lua `%f`) | ε, inspecting the units the assertion looks at; **inexact** |
| lookahead `(?=X)` `(?!X)` | ε for the main thread, plus a side thread that runs `X` and only counts inspection; **inexact** |
| lookbehind | ε, with its static length added to the left context `K`; **inexact** |
| backreference | `[\s\S]*` (any continuation); **inexact** |
| Lua `%bxy` | a depth counter, exact |
| anything else | `[\s\S]*`; **inexact**, and lint L3 reports it |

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
lies before the run's end, and so `R ≤ E`. For patterns without inexact
constructs, the Pike VM's threads are exactly the paths a backtracking engine
explores until it finds the leftmost-first winner. *E* then equals *R* up to
the inspected stop unit, so the meter does not overcharge ordinary patterns.

**The window lemma (identity).** The lexer runs the engine on a window that
ends at `p + E`, as if the text ended there. The window keeps exactly the
left context the port uses today: `K = 0` for ports that match on a slice
starting at *p* (Python `remaining`, Elixir sub-binaries); for ports that
match in the whole source with an offset (TS sticky `lastIndex`, Dart
`matchAsPrefix`), *K* is the longest look-behind the pattern needs (1 for
`\b`). The engine's result on the window equals its result on the full text.
The proof: by the definition of *R*, every text that agrees with
`t[p, p + R)` gives the same result. The window is one such text, because
`R ≤ E`. The window also confines engine-internal prescans, which the thread
model does not see. PCRE's required-character search and similar literal
prescans can read past the threads; inside a window they read at most *E*
units, so *E* bounds the engine's total reading too. A lookbehind of
unbounded length (JavaScript allows one) would need `K = p`, which means
copying the whole prefix on every scan. The meter compiler treats such a
lookbehind as opaque, and lint L3 reports it.

**Windows by host.** Python, Ruby and Elixir match on a slice that starts at
*p* today, so for them `K = 0`:
- Python: `source[p : p + E]`. Today Python copies the whole remainder,
  `self._source[self._pos:]`, on every scan, which is O(n) per scan on its
  own. The window replaces that copy. Python must **not** switch to
  `pattern.match(source, p, …)`, because that changes what `^` and
  lookbehind see at *p*.
- Ruby: `source[p, E]`.
- Elixir: `binary_part(source, p, E)`, a sub-binary (O(1)).

TypeScript and Dart match in the whole source at an offset:
- TypeScript: `source.slice(p − K, p + E)` with `lastIndex = K`.
- Dart: `substring(p − K, p + E)` and `matchAsPrefix(window, K)`.

Copying is O(E + K), which is already charged.

**The static shortcut.** If the meter program has no loop, the pattern's
language is finite. *E* is then bounded by `A(P)` without running the
meter, and `O = 0` by definition. The window is `min(A(P), remaining)`.
Operators, punctuation and literal keywords, the majority of patterns, take
this path. The meter runs only for open-ended patterns such as identifiers,
numbers, strings and comments.

**The cap.** The meter stops and refuses once the overread already certain
(furthest inspected position − last position any thread matched − *A*)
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
| Python | `re` | M2 with `endpos` | reads `.tokens` at runtime: the meter compiles at load |
| Ruby | Onigmo | M2 | the compiler drops transitions until its ports-track lexer PR (F12) |
| Dart | `RegExp` | M2 | conformance tests pin source hashes |
| Lua | Lua patterns (translated) | M2 over the *translated* pattern | the meter models `%b` and `%f` |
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

- **Severity.** A warning by default. It is raised to an error for a pattern
  in an F10 region group (F10 already says such patterns should begin with
  the closing bracket) and for a pattern in a `relex:` target mode that has
  no `# scan-hazard: accepted <reason>` comment on its line. The lint
  never decides a token.
- **Inventory.** Each port's grammar-tools tests pin the hazard list of
  every grammar in the repository. A new hazard therefore appears in review
  as a diff, and it is not lost in warning output.
- **What defeats it.** It is a sufficient pattern, not a proof. Hazards that
  come from combining two patterns, or from transitions, escape it. The
  budget does not depend on it.

### L2. The backtracking lint

This lint warns about nested unbounded quantifiers over overlapping
languages, `(x+)+`, `(a|a)*`, `(\w+\s?)*`. Those take super-linear time
*within* a window on backtracking engines, which § *Cost model* 7 leaves
uncovered. Existing grammars get warnings and a pinned inventory; new
grammars get errors.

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
| L1, L2, L3 lints | hazards at grammar-review time | hazards built from combinations | the meter compiler (shared with the budget; see open question 2) |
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
   - the reading-cache charge: reusing a reading costs `1 + len`.
2. **The reproducers, as timing tests.** The time until refusal at *4k*,
   divided by the time at *k*, must be below 8 (quadratic gives 16). Each
   size takes the best of several passes, with *k* large enough that the
   n-dependent time is at least ten times the fixed setup. There is also a
   generous absolute ceiling (refusal within 1 s at 1 MB in release builds).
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
5. **Meter vectors.** A shared vector file of `(pattern, flags, text, p, E,
   m)` records lives beside the grammars; the first implementing PR fixes
   its path. Every M2 port reproduces every vector exactly. Rust runs the
   reference meter next to M1 on every corpus scan and checks
   `E_meter ≥ E_dfa − 1`. The one unit of slack is for the DFA's one-byte
   match delay and end-of-input step. A larger gap means one of the two is
   unsound, and it is investigated, not tolerated.
6. **Headroom.** Over every grammar's corpus, in `tokenize()` and in lazy
   mode, each port records `overread / (16 n + 2^20)` and asserts that it is
   at most ¼. A grammar that breaks this is a finding to fix in the grammar
   or the constants. The limit is not raised silently.
7. **Lint inventories.** L1, L2 and L3 lists are pinned per grammar. A test
   fails when a hazard is added or removed, so the change shows up in review.

## Rollout

Each step is one PR in one port, under about 1,500 lines.

0. **This spec**, with the F12 §7 pointer.
1. **Rust lexer and parser** (closes #21944 for Rust; backs up #21933): M1
   stepping, the overread counter and lexer budget, scan-cache entries that
   store *O*, the token-source charge, the `1 + len` reading reuse, and
   obligations 1–4 and 6. Rust goes first because it has the scan cache, an
   exact mechanism needing no meter, and the issue's reproducer. Its counts
   then serve as the independent check for every meter.
2. **TypeScript grammar-tools**: the meter compiler (the reference),
   L1–L3 with inventories, and the vector file.
3. **TypeScript lexer and parser**: M2, the budget, the scan cache (#21941's
   follow-up), the token-source charge, and obligations 1–6.
4. **Every other port, in two PRs each:**
   - **PR A, the lexer** (meter or M3, counter, budget, obligations 1–6 for
     `tokenize()`). It does not depend on F12, because #21925 affects every
     port today, so it can land before the port's F12 work.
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
| grammar-tools in every port | Gain the meter compiler (M2 ports) and lints L1–L3 |

## Open questions for the owner

1. **A budget on by default in `tokenize()`.** This changes behaviour for
   every grammar in every port: a pathological input that is now slow
   becomes an error. The recommendation is on by default, with the limits
   injectable and no off switch. A tool that lexes only trusted input could
   instead want an explicit opt-in.
2. **Where meter programs are built.** The recommendation is that each
   port's grammar-tools compile them, because Python reads `.tokens` at
   runtime and each port already compiles its own grammars. The alternative
   is one generator (for example Rust's, using `regex-syntax`) that emits
   meter programs as data into every compiled grammar, plus a runtime path
   for Python. That means less code in total, but adds another set of hash
   pins and makes every port depend on one implementation. The meter vectors
   (obligation 5) are what keep per-port compilers consistent.
3. **R1 companions in shared grammars.** Adding `refuse` companions for
   unterminated comments to the ES, TS and other C-family grammars changes
   how unterminated input fails in every port, and it needs per-grammar
   review. The recommendation is yes, after the budgets land. It is not
   required for safety.
4. **Rust before TypeScript.** For F12 the owner chose TypeScript first.
   For F13 this spec recommends Rust first, for the reasons in *Rollout*,
   step 1. Please confirm, or ask for TypeScript first. In that case the
   TypeScript meter would ship without the Rust cross-check until step 1
   lands.

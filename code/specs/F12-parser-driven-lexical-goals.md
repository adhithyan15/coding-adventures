# F12 — Parser-driven lexical goals

**Status:** proposed 2026-10-21; amended 2026-12-17 and 2026-12-18 (§7:
scan cost, see [F13](F13-lexer-scan-cost.md)). Phase 0 is built.
The owner confirmed decisions 1 and 3 on 2026-12-17, changing 3 to
"TypeScript first, Rust next" (see *Decisions* at the end). Decisions 2 and 4
are closurec-specific and stay provisional. The 2026-12-17 amendment adds:
- a survey of how languages in general depend on context when lexing;
- the external-scanner interface;
- the order the pipeline stages run in;
- the TypeScript track (issue #21879).

Builds on [F04](F04-lexer-pattern-groups.md) (pattern groups),
[F10](F10-declarative-lexer-modes.md) (declarative modes) and
[F11](F11-grammar-token-adjacency-predicates.md) (adjacency predicates and
automatic insertion), and resolves F10's "Residual Hard Cases". It replaces
the heuristic context stack tried on the local branch
`claude/closurec-regex-after-brace`, which was never pushed.

**The governing rule.** The `lexer`, `parser` and `grammar-tools` packages
are shared infrastructure for every language. They must never name a
language, a token kind or a keyword. Context sensitivity enters through
mechanisms that any grammar can use:
- declarative data in `.tokens` and `.grammar` files;
- narrow interfaces that a language package implements and injects at its
  own boundary.

Every mechanism is opt-in. A grammar that uses none of them lexes the whole
file and parses it exactly as before.

## The problem

ECMAScript does not have one lexical grammar. It has several *goal symbols*,
and the syntactic grammar picks one at each point (ECMA-262 §12):

```text
InputElementDiv                   / and /= are operators
InputElementRegExp                / starts a regular-expression literal
InputElementRegExpOrTemplateTail  … or } continues a template
InputElementTemplateTail          } continues a template, / divides
InputElementHashbangOrRegExp      start of a Script or Module
```

The spec puts it plainly: the goal is "whichever is permitted by the syntactic
grammar at that point". Only the parser knows that.

Today closurec lexes the whole file before parsing. The ES2025 `.tokens` file
guesses the goal with F10's flat token-to-mode table. The guess is right after
almost every token, but wrong after `}` and after `if (…)`. A wrong guess either
rejects a valid program or silently compiles it to a different one:

```text
{ a }⏎/foo/g.exec(s)          → SIMPLE: ({a})/foo/g.exec(s)     (miscompile)
function f(){ return 1 }⏎/x/g.test(s)  → parse error             (rejection)
```

### Why not a smarter lexer

Branch `claude/closurec-regex-after-brace` (fix B) ported Acorn's
token-context stack into `javascript-lexer` and went through three
security-review rounds. Each round found a new desync, and each fix needed
more of the parser's knowledge inside the lexer:

| Round | Desync | Knowledge the lexer had to grow |
|---|---|---|
| 1 | `o = {}⏎{…}⏎/re/`, `static {`, `catch {`, `export default {` | ASI, class bodies, operand keywords |
| 2 | `Array.of⏎{…}⏎/re/`, `var await⏎{…}` | for-of heads, async function bodies |
| 3 | `class A { async() { await⏎{…} } }` | method-name position vs `async` modifier |

The rounds did not converge, because the lexer was slowly re-deriving the
parser. Some cases it cannot decide without the parser at all: computed
`async` method keys, expression-bodied async arrows, and module top-level
`await`. The decision belongs to the parser.

## How Closure does it

These names were checked against the oracle jar (v20260915) with `javap`:

- `Scanner.nextToken()` always scans `/` and `/=` as the `SLASH` and
  `SLASH_EQUAL` operators. The scanner never guesses.
- `Parser.parsePrimaryExpression` reaches `parseRegularExpressionLiteral()` on
  `SLASH`/`SLASH_EQUAL`. That calls `Scanner.nextRegularExpressionLiteralToken()`,
  which runs `clearTokenLookahead()` and rescans from the slash as a regex body
  (`skipRegularExpressionBody`, …).
- Template continuation works the same way. After a substitution, the parser
  calls `nextTemplateLiteralToken()` to rescan the `}`.
- ASI is inline: `eatPossiblyImplicitSemiColon()`.

## Design: relex on mismatch

closurec's parser is the shared packrat `GrammarParser`, not a hand-written
one, so this design keeps the grammar in charge. When the grammar expects
terminal **T** at token index *i*, finds token **U** there, and the grammar
declares that **U** may be re-read as **T** in lexer mode **M**:

1. The parser asks its token source to re-lex from the byte offset where
   token *i* starts, forcing the first token into mode **M**.
2. If the result is a **T**, the match succeeds and the parse goes on.
3. Tokens after *i* are re-lexed lazily, as the parser reaches them.

The engine already does this for one case. `split_angle_bracket_run` splits a
`>>` token when a generic closer `>` is expected. It records an undo entry,
invalidates the affected memo entries, and is undone on backtrack. F12
generalizes that mechanism from "split a token" to "re-lex from here".

### 1. Declaring relex rules (grammar data, not code)

A new `relex:` section in `.grammar` files:

```text
relex:
  REGEX           from SLASH | SLASH_EQUALS  in mode default
  SLASH           from REGEX                 in mode div
  SLASH_EQUALS    from REGEX                 in mode div
  TEMPLATE_MIDDLE from RBRACE                in mode template
  TEMPLATE_TAIL   from RBRACE                in mode template
```

The modes are the F10 groups that `es2025.tokens` already declares. grammar-tools
validates the section: terminals and modes must exist, and the F10 security
caps apply. A grammar without the section behaves exactly as today.

Rules go in both directions, so the F10 table remains a **first guess**. It is
right almost everywhere, so a typical file needs no re-lexing at all, but it
is no longer trusted. The parser is the authority.

### 2. Resumable lexing (`lexer` crate)

- `GrammarLexer::snapshot() -> LexerState` and `restore(LexerState)`. The
  state is the byte position, line and column, group stack, bracket depths,
  template entry depths, last emitted token, skip flag and whether a
  `LEX_ERROR` has ended the stream (below).
- **Snapshots are O(1).** The stacks in the state (group stack, template
  entry depths) are persistent: a push or pop builds a new top that shares
  everything below it, and a snapshot keeps a reference instead of a copy.
  Copying them would cost O(depth) per snapshot, so a parser holding one
  snapshot per token would need O(tokens × depth) memory (322 MB from 20 KB
  of nested input in the first Rust port). The bound in §3 relies on this.
- `next_token_in_mode(Option<&str>)` lexes exactly one token. A mode, if
  given, overrides the active group for that token only.
- **Errors are deferred.** A wrong guess can run into text that does not lex.
  For example, `/'/` read as division opens a string that never closes. The
  lazy source turns that into an error token that only fails the parse if the
  parser actually needs it. Today the whole tokenize aborts before the parser
  can correct anything.
- **A `LEX_ERROR` ends the stream.** After one, every call, in any mode,
  returns EOF just after it, without scanning, until a `restore`. No rule can
  consume a `LEX_ERROR`, so nothing after it is reachable without a restore.
  Lexing on would also be quadratic: in `'\'\'\…` every failed string
  attempt scans to the end of the source, and each `LEX_ERROR` moves on by
  one character (40 KB took 0.8 s in Rust; 200 KB took 15 s in TypeScript,
  2 ms once stopped). An unknown mode is still refused first.

### 3. A token source behind `GrammarParser` (`parser` crate)

- `tokens: Vec<Token>` becomes a buffer, filled through an optional
  `Box<dyn TokenSource>`. Vec-built parsers (every other grammar) are
  unchanged.
- `TokenSource::fill_to(i)` and `relex_at(i, mode) -> Option<Token>`.
  `relex_at` truncates the buffer at *i*, restores the snapshot for token *i*,
  and lexes one token in `mode`.
- Snapshots are stored only for tokens of a relex `from` kind (`SLASH`,
  `SLASH_EQUALS`, `REGEX`, `RBRACE`), which keeps memory bounded by those
  tokens.
- **Undo.** The token stream is a pure function of the source and an
  **override map** from token index to mode. A re-read at `pos` sets
  `override[pos]`, drops the overrides after `pos` (they named tokens of the
  old stream), rewinds the lexer and truncates the buffer. Its undo record
  holds only the override entries at or after `pos`; undoing puts them back,
  rewinds and truncates again. Lexing is deterministic, so the old suffix
  never has to be stored. (Storing only `previous_mode`, as first planned,
  is not enough: a left-recursion growth attempt can re-read an earlier
  token while a later override is still live, and the undo must restore
  that later override too.) Re-reads are undone newest first when the
  element that made them fails, after every lookahead, and when a growth
  attempt does not grow.
- **Memo.** Each entry records the highest token index its computation
  looked at, lookahead included (`maxExamined`). Accepting a re-read of
  token `pos` moves the entries with `maxExamined >= pos` into the undo
  record; undoing it drops the entries with `maxExamined >= pos` (they were
  computed from the new tokens) and puts the moved ones back. Left-recursion
  guards are never moved. (`end_pos < pos`, as first planned, misses results
  whose lookahead passed their end, and dropping entries on undo instead of
  restoring them made backtracking repeat every re-read: in the TS tests,
  30 failing alternatives cost 60 re-reads instead of 30.) `furthest_pos` and
  the expected set are reset when they lie at or past `pos`.
- **Look, then commit.** `peek_at(i, mode)` lexes token *i* in `mode` from
  its snapshot and puts the lexer back, changing nothing. The parser commits
  with `relex_at` only when the peeked token is the one it expects, so a
  reading that does not fit costs one token. (Committing and undoing it
  moved every live override after *i* twice: a walk that tried a re-read at
  each of n tokens below n accepted ones cost O(n²), 28 s for 16 KB in the
  TS port's fourth security review.)
- **Reading cache.** A reading of token *i* depends only on the lexer state
  before *i*, which changes only when an override before *i* does. The
  source keeps each reading of a token that may be re-read, by mode, with
  the lexer state after it, and drops readings past *i* when it truncates
  at *i*. Retrying a position, peeking then committing, and re-reading after
  an undo reuse them, so the lexer's work at one position (a megabyte of
  whitespace before the token, a pattern that scans to the end and fails)
  is done once. (Fifth security review: without it, the grow loop's retry at
  one position redid that work each time; 1 MB took 24 s.)
- **A source that failed stays failed** (#22384). An error part-way through
  an operation can leave the lexer, the buffer and the overrides out of
  step: a peek whose lexer raised left the lexer at the peeked token, and
  the next read repeated part of the input. `peek_at` puts the lexer back in
  a `finally`, and after any error every later call on the source raises
  (the first error again, or one naming it).
- Positions stay token indices. AST positions come from token line and column
  as today.

### 4. ASI

`asi.rs` retries the parse after inserting a synthetic `;` *before a token
index*. Re-lexing can shift indices, so insertions are keyed by the **byte
offset** of the following token instead. The source injects them on every
(re)lex. The restricted-production pre-pass is keyed by byte offset in the
same way.

Precedence follows §12.10 automatically. Re-lexing happens *during* a parse
attempt, and ASI only after one fails. So `a⏎/b/g` stays a division, because
the `/` legally continues the expression. That is exactly the case where
§12.10 forbids inserting a semicolon.

### 5. Prerequisite: the ExpressionStatement lookahead

ECMA-262 §14.5 says an `ExpressionStatement` may not start with `{`,
`function`, `class`, `let [` or `async function`. The ES grammars do not
enforce this, so the parser accepts `{a}/foo/g.exec(s)` as the expression
`({a})/foo/g.exec(s)`. If both readings parse, the parser has no mismatch to
trigger a re-lex. The restriction (a negative lookahead in `.grammar`) must
land first.

On its own it turns the silent-miscompile class into fail-closed refusals at
SIMPLE and ADVANCED. Several fix-B review findings had this as their
amplifier.

> **Phase 0 status (implemented):** every `es*.grammar` now writes
> `expression_statement = !( … ) expression SEMICOLON`. The lookahead set is
> `{ LBRACE, "function" }` for ES1–ES5, adds `"class"` and `"let" LBRACKET`
> from ES2015, and adds `"async" "function"` from ES2017. There are two
> divergences from the spec, and both fail closed:
>
> - The `async function` arm has no `[no LineTerminator here]` check. The Ruby
>   grammar port has no adjacency predicates (F11), so `async⏎function f(){}`
>   is refused.
> - ES5's Block holds only statements, so `{ function f(){} }` in ES5 is now
>   refused. Before, it was read as a function expression that binds nothing.
>
> The explanation sits at the end of each grammar file rather than above the
> rule, so the compiled grammars' line numbers for later rules do not shift.

### 6. Token consumers outside the parser

closurec tokenizes directly in `whitespace_only.rs`, `refusals.rs`,
`defines.rs`, `print_tree.rs` and `run.rs`. They would keep seeing the guessed
stream, so they move to the **resolved** stream: the buffer exactly as the
successful parse consumed it. The new entry point is
`javascript_parser::parse_javascript_resolved(source, version) -> (ast, tokens)`.

WHITESPACE_ONLY then needs a successful parse, and fails closed if there isn't
one. Closure's WHITESPACE_ONLY parses too, so this is parity. It also removes
the amplifier behind #17939, where a token-only emitter turns any lexer desync
into code.

### 7. Cost and denial of service

- One re-lex costs a rewind, lazy re-lexing of whatever suffix the parser
  goes on to read, and moving the memo entries it makes stale.
- **Each re-read must cost what it changes, not what exists.** A scan of the
  whole memo per re-read (O(rules × tokens)) made valid input with one
  correction per statement quadratic: 16,000 statements took 16 s in the
  TypeScript port's first draft. Memo entries are therefore also filed by
  `maxExamined`, and invalidation visits only the buckets at or past the
  re-read. Overrides are kept sorted by index, and snapshots in an array
  truncated by length. The same input now parses in about 0.25 s, and a
  test checks that 4× the input takes well under 9× the time.
- Backtracking can re-lex the same index more than once. Cap the total at
  `4 × (relexable tokens) + 64` re-lexes. Going over the cap fails closed with
  a parse error, never a guess.
- The attempt cap bounds how many re-reads happen, not what they cost, so
  a **work budget** bounds the total too. It is one counter: once a parse
  has re-read anything, every element match (rule calls and memo hits
  included), every node rebuilt from the memo, every skipped newline, every
  token lexed or peeked plus the characters it consumed, every reading
  reused from the cache, every override entry moved, and every memo bucket
  visited and entry moved is charged, and the total may not exceed
  `16 × (grammar rules) × (tokens seen) + 8 × (characters seen) + 2^20`.
  Going over fails closed. The lexer reports how far it has read
  (`offset`); the character term keeps a file with one huge comment
  parseable now that re-lexing is charged by the character.
  - Why one counter: three security-review rounds each found a path the
    previous budget did not charge (memo scans, the unwinding after undo,
    re-walking memoized results above an undone re-read: 17 s for 12 KB).
    Charging every step bounds paths nobody has found yet.
  - The token source reports its own work (`work_count`: tokens lexed and
    the characters they consumed, readings reused, override entries moved),
    so a source cannot hide work that grows with the input. The fourth
    review found override moves left out of it, the fifth the characters.
  - Not charged: a pattern that scans far and fails consumes nothing. The
    reading cache means each reading is lexed once per state before it, so
    this costs a re-read no more than `tokenize()` pays for the same text.
  - Calibration: ordinary ES2025 code costs about 1.2 × rules × tokens
    (steady from 276 to 13,000 tokens), so the factor of 16 leaves more than
    10× headroom; a test keeps real code under a quarter of the budget.
  - Work before the first re-read is not charged: it is the ordinary
    packrat parse every token-array parser does too.
- A lazy parser is single-use; a second `parse()` is refused.
- **One lexer, one parser** (#22360, #22384). A lazy parser takes a fresh
  lexer: its offset must be 0, and the parser claims it for good (an
  interface method in Go and TypeScript, a weak identity table in Python),
  so no second parser can drive it. The token source also tracks the offset
  it left the lexer at, keeps every saved state with its offset, and fails
  the parse when the lexer is anywhere else before it lexes or saves a
  state. Without these, a lexer left partway through its input by a failed
  parse gave a second parser a tree for a suffix of the source.
- **Per-token work that is not charged must not grow with the grammar.**
  Checking whether a token may be re-read, finding the mode for a mismatch
  and finding a cached reading are hash lookups, never scans of the
  `relex:` section or of the modes tried. A section holds at most 4096
  (target, from) pairs in all (`MAX_RELEX_PAIRS`), and the parser holds a
  grammar built in code to the same caps.
- **Lookahead and re-reads.** A lookahead's re-reads are undone with it, so
  `&(X)` succeeds when the token *could* be re-read as X, even if the
  stream the parse keeps does not have X there; `!(X)` fails in the same
  case. Grammar authors should not use a positive lookahead as a guard
  that a security decision depends on.
- With the F10 guess in place, real files need re-lexing only after
  mispredicted `}`/`)` slashes, which is rare.

> **Amendment 2026-12-18: what a scan examined** ([F13](F13-lexer-scan-cost.md),
> issue #21944). The work budget as built is `16 × rules × tokens seen +
> 8 × characters seen + 2^20`. Each lexed token is charged `1 + characters
> consumed`, which misses a pattern that reads far and then fails. The first
> peek in a `relex:` target mode at each attempt position is therefore
> uncharged, and the total is O(n²) under the cap. Under F13:
> - the lexer counts **overread**, the units a scan examined beyond its
>   token. The count never rewinds on `restore`, and the lexer has its own
>   budget for it;
> - the token source adds the overread delta to each charge;
> - reusing a cached reading costs `1 + len(token.value)`;
> - scan-cache entries store their overread.
>
> The ports track below includes F13's lexer and token-source changes in
> "re-reading in full" (Decision 3).

## Generality: how languages depend on context when lexing

The owner's test for this design: survey how languages in general depend on
context when lexing, and check that the shared mechanisms cover them without
anything language-specific. They fall into seven classes.

| # | Class | Examples | Mechanism |
|---|---|---|---|
| 1 | The parser's position decides what a token is | `/` as regex or division in JS, TS, Ruby, awk; `>>` that closes two generic lists in Java, C#, C++, Rust, TS; contextual keywords (C#, Kotlin, Swift, TS `type`/`as`); SQL's non-reserved words; Fortran, which has no reserved words | **F12 relex rules** (this spec) |
| 2 | Nesting the lexer must count | interpolation with nested braces (JS templates, Kotlin `${}`, Swift `\( )`, C# `{}`, Python 3.12 f-strings, Ruby `#{}`, Dart, shell `$( )`); nested block comments (Rust, Haskell, OCaml, Swift, Scala, D) | F04/F10 group stack with push/pop; the F12 relex rules correct a wrong guess at `}` |
| 3 | A delimiter chosen in the source must be remembered | Rust `r#"…"#`, C++ `R"d(…)d"`, Lua `[==[…]==]`, Markdown fences, Ruby/Perl `%q{…}`, heredocs in shell, Ruby, Perl and PHP | A single pattern only where the engine has backreferences (JS does; Go's RE2 and Rust's `regex` do not). Otherwise, and always for heredocs (the body starts on the next line while the current line goes on): **external scanner** (below) |
| 4 | Meaning depends on line breaks or spacing | JS/TS semicolon insertion and restricted productions; newline-terminated statements in Go, Kotlin, Swift, Scala; Ruby's `f -1` vs `f - 1` | **F11** predicates and `@asi` |
| 5 | Indentation or layout | Python INDENT/DEDENT; YAML; Nim; layout in Haskell, F#, Elm and Idris | Python-style indentation: a token filter stage. Haskell's rule that the parser closes the block when the next token cannot continue it, `parse-error(t)`, has the same shape as `@asi` (insert when the parse cannot go on). Its layout stack lives in an **external scanner** |
| 6 | The lexer needs the symbol table | C and C++ typedef names (the "lexer hack"); C++ template names; Perl barewords and prototypes | Relex rules give the grammar both readings, for example `TYPE_NAME from NAME`. Choosing between them needs a **semantic predicate** hook (reserved below, not designed here) |
| 7 | Lexing requires running the program | Perl in general, TeX catcodes, Lisp reader macros, Raku slangs, Forth | **Out of scope.** No static grammar can lex these; a language package must run its own reader |

Classes 1, 2 and 4 are all that the ECMAScript and TypeScript work needs.
The repository's other grammars handle classes 3 and 5 today with per-language
lexer code or token filters. The external scanner gives that code one shared
interface and makes it safe to re-lex through. Class 6 needs a
semantic hook. Class 7 is out of reach of any static grammar, and the design
does not pretend otherwise.

The split follows tree-sitter, which parses hundreds of languages with exactly
this division:
- a declarative grammar;
- a lexer told which tokens the parser can accept;
- an optional per-language external scanner, which takes the cases a pattern
  cannot.

## External scanners

**Specified now, built when a grammar first needs one** (class 3 or 5). No
grammar in the repository needs one for #21879.

A `.tokens` file names the terminals that a scanner produces:

```text
external:
  HEREDOC_BODY
  RAW_STRING
```

The language package implements one narrow interface and injects it when it
builds the lexer. The shared packages know only the interface:

```text
interface ExternalScanner<State> {
  // wanted = null: the lexer's own guess pass. Return a token, or null to
  // let the patterns try. wanted = T: the parser asked for terminal T here
  // (a relex request). Return T's length, or null for "no T here".
  scan(text: ReadOnlyText, offset, state: State, wanted: Terminal | null)
    -> { terminal, length, state: State } | null
  initialState(): State
}
```

The rules:

- **Pure.** A scanner gets the text and its own state value, nothing else. It
  receives no host services: no files, no clock, no environment
  (CLAUDE.md §17). A capability it needs is a bug in the grammar.
- **Value state.** `State` is an immutable value that can be compared and
  hashed. F12's snapshots and undo store it, and memo entries key on it, so
  re-lexing through a scanner is as deterministic as re-lexing through
  patterns.
- **Bounded.** One call reads at most the same bounded length as one pattern
  match (the F10 security caps). Going past the cap is an error token, never
  a guess.
- **Ordered.** In a mode, the scanner is consulted before the patterns, only
  for the terminals its grammar declared. A token it does not claim falls
  through to the patterns, so a scanner cannot shadow a pattern token by
  accident.
- **Errors are deferred,** as in §2: an error token fails the parse only if
  the parser needs it.

**Semantic predicates (class 6) are reserved, not designed.** Such a hook
would let the parser consult language-owned state, such as declared type
names, through an injected interface with the same purity and value-state
rules. It gets its own spec when a grammar needs it.

## The pipeline, in order

Each stage is optional. A grammar declares what it uses, and the language
package assembles the stages at its own boundary (dependency injection, not a
registry):

```text
source text
  → lexer
      patterns + group stack           F04
      first-guess mode transitions     F10
      external scanners                (above)
  → token filters                      e.g. INDENT/DEDENT; the existing
                                       pre-parse hooks
  → lazy token source                  F12 §3: relex on mismatch
  → parser
      adjacency predicates, @asi       F11
      relex requests                   F12 §1
      semantic predicates              (reserved)
```

Two existing special cases become ordinary uses of the general mechanism:

- **Splitting `>>` in generics** (`split_angle_bracket_run` in the Rust
  parser) is a relex rule: `GREATER_THAN from RIGHT_SHIFT | UNSIGNED_RIGHT_SHIFT
  | GREATER_EQUALS | RIGHT_SHIFT_EQUALS in mode angle`. A grammar declares an
  `angle` group whose only own pattern is `GREATER_THAN = ">"`. Ports that
  lack the splitter (TypeScript) get it from F12, with no new code.
- **The template brace-depth override** stays as the first guess. Relex
  rules correct it.

## What changes for existing pieces

| Piece | After F12 |
|---|---|
| F10 regex/div table in `es2025.tokens` | Kept, as the first guess |
| F10 Residual Hard Cases 1–3 | Resolved by the parser |
| Template brace-depth override in `GrammarLexer` | Kept as the guess; the relex rules correct `${ /}/ }` |
| Fix B's `brace_context.rs` and `LexerContext::set_mode` | Not needed; the branch stays unmerged |
| `asi.rs` | Insertions keyed by byte offset |

## Phases

One PR each, every one under about 1,500 lines:

0. **Grammar:** the ExpressionStatement lookahead (§5). Regression fixtures:
   `{ a }⏎/foo/g.exec(s)` must fail to parse rather than miscompile. Lands
   independently and immediately closes the silent-miscompile class.
1. **lexer:** `snapshot`/`restore`, `next_token_in_mode`, deferred errors. No
   behaviour change.
2. **parser and grammar-tools:** the `relex:` section (parse, validate, compile
   into the Rust compiled grammars), the `TokenSource`, the undo log and memo
   invalidation. Tested on a toy grammar.
3. **javascript:** the relex rules in `es2025.grammar`, the lazy source in
   `javascript-parser`, and byte-offset ASI. Every input from fix B's tests
   and its three review rounds becomes a parser fixture, checked against the
   Closure jar and node, and the test262 grow-only list must not regress.
4. **closurec:** token consumers use the resolved stream; WHITESPACE_ONLY
   parses.
5. **Optional:** template relex rules; the other editions (ES5–ES2024 have no
   `div` mode; give them one, or let them rely on re-lexing).

### TypeScript track (issue #21879; runs first)

The TypeScript build tool's check, which blocks every way of starting a
program outside its launcher modules, should run on the parser generated from
the repository's TypeScript grammar. That needs F12 in the TypeScript
`lexer`, `parser` and `grammar-tools` packages, and a TS 5.8 grammar that
reads real modules. One PR each:

- **T1, lexer (TypeScript):**
  - `snapshot()`/`restore()` and `nextToken(mode | null)` (named
    `nextToken`, not `nextTokenInMode`: the mode is optional);
  - deferred error tokens.

  No behaviour change for any existing grammar.
- **T2, grammar-tools and parser (TypeScript):**
  - the `relex:` section: parse, validate, and emit it into the generated
    `_grammar.ts`;
  - a `TokenSource` behind `GrammarParser`;
  - the undo log, memo invalidation and the re-lex cap (§7).

  Tested on a toy grammar, with a negative control: the same input fails
  without the rule.
- **T3, grammar (TS 5.8), shared by every language** (owner decision
  2026-12-18). `ts5.8.tokens` and `ts5.8.grammar` are not forked for
  TypeScript: the change lands in the shared files and in every port's
  compiled copy. Decision 3 holds, so the `relex:` section lands only after
  every port with a grammar-driven TypeScript consumer re-reads (the ports
  track below). In order:
  - **T3a, lexer modes:** port the ES2025 F10 modes (`div`, `template`,
    `template_div`) into `ts5.8.tokens`, using ES2025's current `template`
    patterns, not ts5.8's older `\$[^{]` variant. Every port's lexer already
    parses groups and transitions. The TypeScript, Ruby and Lua grammar
    compilers drop `start_mode` and `transitions`, so their compiled
    grammars never switch modes. TypeScript's is fixed before T3a (#21915).
    Ruby's and Lua's are fixed in their ports-track lexer PRs: fixing them
    changes every compiled grammar with transitions in that language
    (ES2015 to ES2025, Ruby, Rust, COBOL, strace), so it needs that
    language's lexer tests. Until then their ts5.8 lexers keep today's
    behaviour. T3a also regenerates every compiled copy and bumps the hash
    pins (Dart conformance tests, `language-frontends-v1/grammars.json`).
  - **T3b, relex rules:** add the `relex:` section, including `angle` for
    `>>`, after the ports track.
  - **T3c, syntax:** extend `ts5.8.grammar` to cover module syntax (import
    and export forms, import attributes), type annotations, generics,
    `as`/`satisfies`, the non-null `!`, classes, async and optional
    chaining, in reviewable steps. Each step regenerates every compiled
    parser grammar and updates the tests that pin AST shape: Go's
    `ts.golden`, Rust `typescript-warrant-ir`'s child indices, Rust's
    `MAX_RULE_DEPTH` floor, and the Dart and Python ts5.8 parser tests.

  Decision 4 does not apply to this track: TypeScript sources are modules.
  Every file under `code/programs/typescript/build-tool/src` becomes a
  parse fixture in `typescript-parser`.
- **Ports track (before T3b).** Each port repeats T1 and T2 in its own
  lexer, grammar-tools and parser, with the same contracts:
  - the lexer: `snapshot`/`restore`, `next_token(mode)`, deferred
    `LEX_ERROR` tokens, `offset`;
  - grammar-tools: parse, validate and compile `relex:`;
  - the parser: the lazy token source, undo, `maxExamined` memo
    invalidation with the stash, look-then-commit, the reading cache, the
    attempt cap and the single work counter;
  - F13's scan cost: the lexer's overread counter and budget, and the
    token source's overread charge (F13 *Rollout*, PRs A and B).

  The TypeScript implementation and its six security-review rounds are the
  reference, and each port's tests include the TypeScript regression
  shapes. One lexer PR and one parser PR per port:

  | Port | Notes from the 2026-12-18 survey |
  |---|---|
  | Rust | next (Decision 3); `typescript-warrant-ir` pins AST indices |
  | Go | `go/parser` golden test reads `ts5.8` at test time |
  | Python | packages embed 71 `compile-grammar` copies (`_grammar*.py`); 30 of them are already stale against their sources on main |
  | Ruby | CI's `ruby-grammar-regen-check` covers its compiled copies; compiler drops transitions (fixed in its lexer PR) |
  | Dart | conformance tests pin source hashes |
  | Lua | compiler drops transitions (fixed in its lexer PR) |
  | Elixir | engines exist; its TypeScript packages are stubs today |
  | Perl | no grammar-driven lexer or parser; `TypescriptLexer.pm` and the TS parser are hand-written. Perl's grammar-tools only reject `relex:` by name. |

  Until a port lands, its grammar-tools reject a `relex:` section with an
  error that names it (Decision 3); today all nine fail with a bare
  "Unexpected character ':'".

  **Go port (T1 and T2, issue #21952).** Same design and limits as
  TypeScript and Rust; F13's overread counter is not part of it. Where Go
  differs:
  - API: `parser.NewGrammarParserWithLexer[S](lx ResumableLexer[S], …)`,
    generic over the lexer's snapshot type (Go does not infer `S` from a
    concrete lexer, so callers write `[lexer.LexerSnapshot]`), and
    `RelexStats()`. Refusals are sentinel errors (`ErrRelexLimit`,
    `ErrRelexBudget`, …) matched with `errors.Is`; the texts are the
    reference ones.
  - `ParserGrammar.Relex` is a field, nil without a section. The line cap
    is in bytes, as in Rust (TypeScript counts characters).
  - `LEX_ERROR` has its own `lexer.TokenLexError` type besides its type
    name, and the parser refuses a token with either mark. End of input is
    recognised by type name, so hand-built token streams work too.
  - The lexer's scan cache is keyed by position and pattern table.
  - Memo entries stay in the token-slice engine's per-position chains;
    invalidation unlinks them (charged per link walked) and the stash links
    them back, so trees, heights and the flat tree are shared code. The
    leading-token alternative run (a token-slice optimisation) is off in a
    lazy parse.
  - `compile-grammar-twig` refuses a grammar with the section: a Twig
    parser reads a pre-lexed token list.
  - Seeds of growing left-recursive rules (the Go engine grows seeds,
    Warth-style; in Rust's a left-recursive call just fails). A hit on a
    seed depends on the tokens the seed looked at, as TypeScript records:
    Go marks each seed before every growth attempt and raises the caller's
    mark to it. A growth attempt can also re-read a token inside its own
    seed before something hits that seed; the seed cannot be recomputed in
    place, so such a hit fails. (The first gap was found by the Go
    security review, the second by the random test written for it. Each
    let a stale tree through, such as `a(Y, Q)` for `a = … | Y Z`.)
  - What a lazy parse now guarantees: a successful parse's leaves spell the
    source, in order, and every node's children derive from its rule.
    Random tests check both over indirect left recursion with gated first
    calls. It does not guarantee the tree a token-slice parse of the final
    tokens would give: with indirect left recursion, an entry built inside
    a growing rule depends on when it was computed (in the token-slice
    engine too), so which entries a re-read invalidates, or a stale seed
    hit failing, can change the outcome. Without re-reads the result is
    byte-identical to the token-slice parse.
  - The frame budget charges a lazy rule level `2 × weight + 1` (lazy
    matching has about twice the frames per element), so a lazy parse at
    `HardMaxFrames` fits the same 64 MB stack as a token-slice parse.
  - Hardened after the Python port's security review (#22360):
    - The relex tables are hashed: a set of `from` names and one of their
      built-in types, and per target a `from -> mode` table keyed both
      ways, so "may this token be re-read" and "which mode re-reads it" are
      at most two lookups each, not a scan of the section. A token can match
      one source by name and another by built-in type; the earlier declared
      wins, as the scan did.
    - grammar-tools caps a section at 4096 (target, from) pairs in all
      (`MaxRelexPairs`), and the parser holds hand-built grammars to all
      three caps.
    - The reading cache is keyed by mode.
    - `ResumableLexer` gains `Claim() bool` (`GrammarLexer`'s is atomic).
      `NewGrammarParserWithLexer` refuses a lexer whose `Offset` is not 0,
      or that another parser has claimed (`ErrLexerInUse`, returned by
      `Parse`). The offset is checked first, so a refused lexer stays
      unclaimed.
    - The token source tracks the offset it left the lexer at (saved with
      every state it keeps) and fails the parse (`ErrLexerFailed`, text
      `ErrLexerMoved`) when the lexer is anywhere else before it lexes or
      saves a state.

  **Python port (T1 and T2, issue #21952).** Same design and limits as Go;
  F13's overread counter is not part of it. Where Python differs:
  - API: `GrammarParser.with_lexer(lexer, grammar)` over any object with
    `snapshot`, `restore`, `next_token(mode=None)` and an `offset` property
    (the `ResumableLexer` protocol), and `relex_stats()`. Refusals are
    `GrammarParseError` subclasses (`RelexLimitError`, `RelexBudgetError`,
    `LexerFailedError`, `LazyParserReusedError`, `LazyPreParseHooksError`,
    `InputDoesNotLexError`) with the reference texts.
  - `ParserGrammar.relex` is None without a section. The line cap counts
    characters, as in TypeScript. `LEX_ERROR` is a string type name only.
  - The lexer's scan cache is keyed by position and pattern group.
  - The memo stays the engine's `(rule, position)` dict; the examined marks,
    buckets and seed marks are side tables. `with_lexer` installs lazy twins
    of the three matching methods on the instance, so the token-list path
    runs exactly its old code, and a lazy parse uses the same Python frames
    per grammar level (no frame budget: deep input reaches the recursion
    limit within a few levels of a token-list parse).
  - The Python engine runs a growth attempt after every successful rule,
    not only left-recursive ones, so a grammar can make more re-read
    attempts than in Go for the same input. Seeds are marked, noted and
    checked for staleness as in Go.
  - Trees hold `Token` objects, not token indexes, so a stale replay shows
    up as a token of another reading (same text and column, another type),
    which "the leaves spell the source" and "every node derives" both miss.
    The Python random tests add a third check: a successful parse's leaves
    are exactly the tokens the parse kept. (Without the stale-seed check,
    `yzzzz` on the seed regression grammar parses to such a tree.)
  - The Python CLI has no Twig command, so there is nothing to refuse.
  - The relex tables are hashed: a `frozenset` of `from` kinds and
    `alts[target][from] -> mode` (first mode wins), so checking whether a
    token may be re-read, and finding the mode on a mismatch, is O(1) per
    token, not O(kinds), and neither is charged to the budget. grammar-tools
    also caps a section at 4096 (target, from) pairs in all
    (`MAX_RELEX_PAIRS`; the rule and per-rule caps alone allow 262,144),
    and the parser holds hand-built grammars to the same cap. Go has the
    same tables and cap since #22360 (above).
  - `LexerTokenSource` requires a fresh lexer: `offset == 0`, and not
    already claimed by another source (`LexerInUseError` at construction).
    The claim is kept in a weak, identity-keyed table, not written onto
    the lexer. Without it, a lexer left part-way by a failed parse let a
    second parse succeed on a suffix of the input. Since the caller still
    holds the lexer, the source also keeps an expected offset (0, then
    each token's end, and the saved offset on every restore; each saved
    state and cached reading carries its offset) and checks it before
    lexing from the current state, before snapshotting, and before a
    peek. A lexer moved by anything else, before `parse()` or during it,
    is a `TokenSourceError`, reported as `LexerFailedError`. The check is
    by offset, so a move undone exactly is not seen (and changes nothing).
    Go checks the same (#22360, above).
  - The reading cache at each token index is keyed by mode (one hashed
    probe), not a list searched by mode: every mode tried at a token
    leaves a reading there, and a grammar may declare thousands of
    groups, so the search was uncharged work growing with the grammar.
- Grammar-only changes do not trigger consumer package builds in CI
  (build-tool maps `code/grammars/**` to no package), so each T3 step runs
  the consumers' tests explicitly and lists them in its PR.
- **T4, F11 in TypeScript:**
  - adjacency predicates and `@asi`;
  - TS semicolon insertion keyed by offset (§4).

  Until T4 lands, a file that relies on semicolon insertion fails to parse,
  so it fails closed.
- **T5, the build-tool check:**
  - move the check's token rules onto the generated syntax tree, with
    `typescript-parser` as a `file:` dev dependency;
  - a file the parser rejects fails the check;
  - the raw-text allowlist stays as the independent layer.
- **T6, the runtime layer:** run the build tool's non-launcher code under
  Node's permission model without child-process or worker access, as an
  independent check.

The Rust track (phases 1 to 5 above) follows. It is the same design, and
T1 to T3 serve as the reference.

## Decisions

These were open questions when the spec was proposed. On 2026-10-22, Claude
settled them provisionally, using the spec's own recommendations. On
2026-12-17 the owner confirmed 1 and changed 3. Decisions 2 and 4 concern
closurec and remain provisional.

1. **Keep the F10 guess as the first guess** (confirmed 2026-12-17). The
   parser corrects it by re-lexing. Always scanning `/` as division, as
   Closure does, is simpler, but every regex would then need a re-lex, and
   any consumer still reading raw tokens would be wrong on every regex.
2. **WHITESPACE_ONLY fails closed on input that does not parse**
   (provisional). Closure's WHITESPACE_ONLY parses too, so this is parity.
3. **TypeScript goes first, Rust next** (changed 2026-12-17; was "Rust goes
   first"). The TypeScript track serves #21879. Ports that have not
   implemented the `relex:` section reject a grammar that uses it, naming
   the extension (the LANG84 rule). They never silently ignore it.
   Confirmed 2026-12-18: the shared `ts5.8` grammar gains `relex:` only
   after every port with a grammar-driven TypeScript consumer implements
   re-reading in full; reading the section as data and parsing with the
   first guess was considered and rejected.
4. **The module goal stays out of scope for closurec** (provisional): its
   parser reads scripts. The TypeScript track reads modules (T3).
5. **External scanners are specified but not built** (2026-12-17). They are
   built with the first grammar that needs one (class 3 or 5).

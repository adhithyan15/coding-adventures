# Parser (Go Port)

**Layer 3 of the computing stack** — Maps token bounds explicitly translating them onto tree AST structures.

## Overview
Parsers convert sequence identifiers resolving syntax patterns incrementally avoiding context misinterpretations. Our parsing implementation explicitly evaluates loops bounding `recursive-descent` formats inside structured `Expression`, `Term`, and `Factor` LL(2) bounds natively evaluating operator precedence correctly natively inside `packages/go/parser` bypassing logic holes.

## Grammar-driven parser (`GrammarParser`, `Compiled`)

`grammar_parser.go` and `compiled.go` interpret a `.grammar` file's rules at runtime with packrat memoization and left-recursion support. Every `*-parser` package in the repo is a thin wrapper over it.

```go
// One-shot (unchanged API):
ast, err := parser.NewGrammarParser(tokens, grammar).Parse()

// Many inputs against one grammar: compile once, reuse (goroutine-safe).
c, err := parser.CompileGrammar(grammar)
ast, err := c.Parse(tokens, parser.Options{
    StartRule: "line",   // any named rule; default is the first rule
    MaxDepth:  2000,     // default 10,000 rule levels, hard ceiling 50,000
})
if errors.Is(err, parser.ErrMaxDepth) { /* hostile or absurdly nested input */ }
```

### Safety properties

- **Bounded recursion.** Nesting deeper than `MaxDepth` returns `ErrMaxDepth` (wrapped in `*GrammarParseError`). It can never overflow the goroutine stack, which in Go is a fatal, unrecoverable process crash. The limit applies to every caller, including ones that never heard of `Options`. A refusal is never swallowed by backtracking: depth exceeded always means error.
- **What the default limit means in practice.** Depth counts grammar rules, not tokens, and each successful step of a left-recursive rule (`e = e PLUS NUMBER`) counts too, so a chain of more than about 10,000 left-associative terms is refused. With the default, the `*-parser` wrappers refuse at roughly: JSON arrays about 5,000 nested levels; Python parentheses about 3,300; TypeScript call arguments about 500. Raise `Options.MaxDepth` (hard ceiling 50,000) via `NewGrammarParserWithOptions` if you really need more. The finished tree is bounded too: a successful parse returns a tree of at most `MaxDepth` levels (memo reuse and left-recursive growth are checked against the subtree's height). Element nesting inside rules also draws on a global frame budget (`HardMaxFrames`, 200,000 weighted frames), so the stack is bounded even at the ceiling; the ceiling of 50,000 is reachable only for rules with a body at most two elements deep, and for deeper rule bodies the frame budget undercuts a large `MaxDepth` (the error then names the frame budget).
- **Memory caps.** `Options.MaxTokens` and `Options.MaxMemoSlots` bound what an untrusted input can cost (`ErrMaxTokens`, `ErrMaxMemoSlots`); both are off by default.
- **Strings that spell keywords.** A grammar literal matches any token with that text. `Options.NonLiteralTokens` lists token types (for example `STRING`) that must never match one. It is empty by default.
- **Tree helpers are iterative** (`WalkAST`, `FindNodes`, `CollectTokens`), so they are safe on trees of any depth.
- **Compiled grammars are cached per `*ParserGrammar` pointer** by the `NewGrammarParser*` constructors. Each entry has a fingerprint (rule count, first-rule address, rule names, top-level body shapes), so adding, removing or renaming rules is noticed and recompiled; an in-place edit deep inside a rule body is not, so call `parser.ForgetGrammar(g)` after one, or better, do not mutate a grammar after use. The cache holds at most 512 grammars and is cleared and refilled when full.
- **EOF semantics.** Reading past the end of the token list yields a synthetic EOF, so `p = A B EOF` accepts `[A, B]`. An EOF token in the middle of the list ends the parse and the rest is ignored: consumers that cannot allow that must reject EOF before the last position. A zero-width repetition iteration stops the repetition but its children are kept.
- **LEX_ERROR tokens are never consumed (F12).** The lexer's one-token-at-a-time API turns text it cannot lex into a `lexer.TokenLexError` token (`TypeName` `"LEX_ERROR"`) so that a parse fails only if it needs that text. No literal, token reference (even one spelled `LEX_ERROR`) or alternative matches one, by either mark, so the EOF the lexer returns after a LEX_ERROR can never end a parse successfully.
- **No error recovery, by design.** A parse returns a complete AST for the whole input or an error and a nil tree. It never skips tokens, never inserts synthetic ones and never returns a partial tree, so callers can fail closed.
- **Cheap memoization.** The packrat cache is two flat slices (no hashing, no per-entry allocation) pooled across parses of one `Compiled`.

- **No wasted left-recursion work.** A compile-time analysis (`leftrec.go`) marks the rules that can reach themselves without consuming a token; only those run the seed-growing loop after a successful match. Everything else skips it, which roughly halves allocations and doubles throughput (about 1.9x on the JSON, expression and strace benchmarks on an M2 Max). The analysis over-approximates (EOF and empty literals count as zero-width, which a tight `MaxDepth` can observe), so a wrong answer can only cost speed, never change a result. Expected-token sets are integer ids; the "Expected A or B" text is built only on error.

- **Flat tree, `ASTNode`s only for the survivors.** While parsing, the engine builds the tree in pooled `int32` arrays (a scratch stack of token indexes and `^node` references, a per-parse `kids` array, a `[]cnode`, and memo slots that store node indexes). `Parse` then materialises `*ASTNode`s for the nodes reachable from the root, into exact-size slabs (ASTNode chunks of at most 256, one cap-clipped children slab, each token boxed once). Failed alternatives, superseded left-recursion seeds and discarded lookaheads cost a few integer writes instead of heap allocations: allocations per parse fell 2.8x to 7x (strace batch 205 to 73, 400-record JSON file 44,816 to 16,039, the TypeScript sample 15,473 to 2,224) and throughput rose 1.18x to 1.52x (JSON 1.4 to 1.5x, strace 1.2x, TypeScript 1.2x; M-series laptop, see the CHANGELOG for the table). No API change: trees are byte-identical, including the legacy quirk that a memo hit is a distinct node sharing the first parse's `Children` with zero positions. `Children` slices are capacity-clipped, so appending to one never overwrites a sibling.

### Compact API: `Tree` and `ParseInto`

If you only need to look at the tree (walk it once, pull out a few fields), skip the `*ASTNode`s entirely. `ParseInto` runs the same engine and leaves the flat result in a `Tree` you can reuse for every parse; in steady state it allocates nothing.

```go
var t parser.Tree // reuse across parses
if err := c.ParseInto(&t, tokens, parser.Options{}); err != nil {
    return err // t is empty (t.Root() == parser.NoNode)
}
var walk func(n parser.NodeID)
walk = func(n parser.NodeID) {
    fmt.Println(t.Rule(n))
    for i := 0; i < t.NumChildren(n); i++ {
        if ch := t.Child(n, i); ch.IsToken() {
            fmt.Println("  token", t.Token(ch.Token()).Value)
        } else {
            walk(ch.Node())
        }
    }
}
walk(t.Root())
ast := t.ToAST() // byte-identical to what c.Parse would have returned
```

Accessors: `Root`, `Rule`, `RuleID`, `NumChildren`, `Child` (a `Child` is a token index or a `NodeID`), `Token`, `Span` (first and last leaf token index), `Position` (the `StartLine`, `StartColumn`, `EndLine`, `EndColumn` an `ASTNode` would have), `IsReplay`; `Compiled.RuleID` and `RuleName` map names and ids.

Things to know:

- **Memo hits are kept visible.** As in `Parse`'s tree, a packrat replay is a distinct node (`IsReplay`) that shares the replayed node's children, with a zero `Position`; `Span` still reports its real token range.
- **Errors leave the Tree empty.** Every refusal and error is `Parse`'s, with the same text and cause; a partial result is never visible.
- **Ownership.** A Tree owns its arrays (nothing aliases the pooled parse state). It keeps a reference to the token slice you passed (after any `PreParse` hooks) without copying it, so do not modify the tokens while you use the Tree. A Tree is not safe for concurrent use; distinct Trees on one `Compiled` are.
- **Bounded reuse.** Between parses a Tree keeps at most 131,072 entries per buffer; a larger one is dropped at the next `ParseInto` or `Reset`.
- **Cost of positions.** The first `Span` or `Position` call after a parse does one O(`NumNodes`) pass and allocates 8 bytes per node (zero allocation applies to the parse plus structural walks: `Root`, `Rule`, `Child`, `Token`). Keep `NodeID`s only until the next `ParseInto` or `Reset`; a replay's identity is its slot (parent, child index), not its `NodeID`. Do not copy a `Tree`.
- **No `PostParse`.** Those hooks transform `*ASTNode`s, so `ParseInto` refuses them; call `ToAST` and apply them yourself.

Run `go test -bench . -benchmem` to see the `BenchmarkParse*` numbers (`BenchmarkParseStraceLike` uses the real strace grammar from `testdata/`).

### Ordered token alternatives

The compiled matcher checks a leading contiguous run of direct token
alternatives with one lookahead. It preserves the grammar's choice order,
newline skipping, legacy token-enum fallback, failed-prefix diagnostics, and
sticky resource-limit behavior. Ordinary `go test ./...` compares the bounded
name/type/newline domain against the frozen parser engine. The optional
test-only SAT miter uses fresh observations from that Go test and the existing
TypeScript solver; it does not add a Node dependency to this package:

```sh
npm ci --prefix code/packages/typescript/test-bootstrap
npm run build --prefix code/packages/typescript/test-bootstrap
node code/packages/go/parser/verify_alt_token_run_sat.mjs
```

The SAT model covers only its explicit 32-row token-input domain. It is a finite
semantic cross-check, not a proof of the Go source or all parser executions.

### Lazy lexing and re-reading (F12 `relex:`)

Some tokens cannot be decided by a lexer alone. In JavaScript, `/` starts a
regular expression where an operand is expected and is division elsewhere;
only the parser knows which. A `.grammar` file can say how to fix a wrong
first guess with a `relex:` section (parsed by grammar-tools, spec F12):

```
relex:
  SLASH from REGEX in mode div
```

"Where the grammar expects a SLASH but the lexer produced a REGEX, read that
text again in the lexer's `div` mode." To do that the parser must pull tokens
from the lexer one at a time, so it can rewind the lexer and re-lex:

```go
lx, _ := lexer.Compile(tokenGrammar)
p := parser.NewGrammarParserWithLexer[lexer.LexerSnapshot](
    lx.NewLexer(source), parserGrammar, parser.Options{})
ast, err := p.Parse()
st := p.RelexStats() // Attempts, Work, Budget: deterministic accounting
```

The parser depends only on the narrow `ResumableLexer[S]` interface
(`Snapshot`, `Restore`, `NextTokenInMode`, `Offset`, `Claim`), which
`*lexer.GrammarLexer` satisfies, so tests and other lexers can be injected.
The lexer must be fresh (offset 0) and is claimed for good: a second parser
on the same lexer, or one built on a lexer partway through its input, fails
with `ErrLexerInUse`, and moving the lexer during the parse fails it with
`ErrLexerFailed`.
`ExampleNewGrammarParserWithLexer` is a runnable version of the snippet.

How it behaves:

- **Same answers without re-reads.** With no `relex:` rules (or none that
  fire) a lazy parse returns exactly what `NewGrammarParser` returns on the
  lexer's `Tokenize` output, trees and error messages alike. A differential
  test checks this over every grammar and corpus file in `code/grammars`
  that the Go lexer can run, plus random token streams. The one exception
  is the stack-frame budget (below): input nested deeply enough to reach
  it is refused by a lazy parse at about half the depth.
- **Look, then commit.** A re-read is first tried without changing anything;
  only a reading that yields the expected token is kept. Every kept re-read
  is logged and undone when the element that made it fails, so the next
  alternative sees the original tokens.
- **Precise memo invalidation.** Each memo entry records the furthest token
  its computation looked at. Accepting a re-read at token `i` moves only the
  entries that looked at `i` or later aside; undoing it drops the entries
  computed from the new tokens and puts the old ones back. Backtracking never
  recomputes, or re-reads, what it had already worked out.
- **Bounded cost.** At most `4 × relexable tokens + 64` re-read attempts
  (`ErrRelexLimit`), and a work budget of `16 × rules × tokens + 8 × bytes
  + 2^20` (`ErrRelexBudget`), charged only from the first re-read on: every
  element tried, memo hit, token lexed (one plus its bytes), override moved
  and memo entry moved or restored. Both refusals are sticky: the parse fails
  closed with a stable message and a `*GrammarParseError` whose `Err` matches
  with `errors.Is`. The ES2025 sample costs 0.64 work units per rule×token,
  far inside the factor of 16.
- **Fails closed on bad lexers.** A lexer error (`ErrLexerFailed`), an
  `Offset` that moves backwards (`ErrOffsetBackwards`), a stream that ends at
  a `LEX_ERROR` instead of an EOF (`ErrInputDoesNotLex`), a reading the
  source promised but did not deliver: each refuses the parse.
- **Single use.** The lexer is read once, so a second `Parse` is
  `ErrLazyParserReused`. Pre-parse hooks need the whole token list and are
  refused (`ErrLazyPreParseHooks`); post-parse hooks run as usual.
- **Left recursion.** A hit on the seed of a left-recursive rule that is
  still growing depends on the tokens the seed looked at, so the caller's
  memo entry is invalidated with them. A growth attempt that re-read a
  token inside its own seed cannot use that seed any more: a hit on it
  fails. What is guaranteed: a successful parse's leaves spell the source
  and every node derives from its rule. With indirect left recursion the
  outcome can still depend on which memo entries a re-read invalidated
  (an entry built inside a growing rule saw the rule's seed at the time),
  so it is not always the tree a token-slice parse of the final tokens
  would give.
- **Bounded stack.** A lazy parse nests about twice the Go frames per
  element (`match` → `matchLazy` → `match`), so each rule level is charged
  `2 × weight + 1` against `HardMaxFrames`; at the budget it fits the same
  64 MB stack as a token-slice parse (checked in a child process).
- **Almost no cost to the token-slice path.** The lazy machinery hangs off
  one `slow` flag the matcher already tested; cachegrind counts of the
  instructions in this package for the expression, strace and TypeScript
  benchmarks are within about 1% of the engine before this change.

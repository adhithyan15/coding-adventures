# Changelog

All notable changes to the `parser` crate will be documented in this file.

## Unreleased

### Added — F12 phase 2: re-lexing where the grammar disagrees with the lexer

- `GrammarParser::with_lexer(lexer, grammar, &relex_rules)` parses from a
  lexer instead of a token vector, reading tokens only as the parse needs
  them. Where the grammar expects `TARGET` and the token is one of a
  `relex:` rule's sources, the token is re-read in the rule's lexer mode;
  if that reading is `TARGET`, the parse goes on with it (`a / b / c` lexed
  `a`, regex `/ b /`, `c` becomes three divisions). `GrammarParser::new`
  is unchanged, and the two parse identically when nothing is re-read.
- `ResumableLexer` (new `token_source` module): the four lexer operations
  the parser needs (`snapshot`, `restore`, `next_token_in_mode`,
  `offset`), implemented for `GrammarLexer`.
- Backtracking undoes re-reads. Each accepted re-read is logged with the
  lexer state and the overrides it replaced; a checkpoint records the log
  length, and restoring one undoes newer re-reads, newest first, after
  undoing `>>` splits. A token the angle-bracket splitter rewrote is never
  re-read.
- Memo entries record how far their computation looked (`max_examined`).
  Accepting a re-read of token p removes the entries that looked at p or
  later and keeps them with the log entry; undoing it drops the entries
  computed from the new tokens and puts the kept ones back. Entries are
  filed by `max_examined`, so a re-read visits only the entries it affects
  and a file with one correction per statement stays linear.
- Fail-closed limits (`RELEX_*` constants): at most
  `4 × re-readable tokens seen + 64` re-read attempts, and one work counter
  (element matches, memo hits, skipped newlines, tokens and characters
  lexed, cached readings, moved overrides, memo entries visited) against
  `16 × rules × tokens seen + 8 × characters seen + 2^20`. The counter
  starts at the first re-read, so input that needs none cannot fail on it.
  `relex_stats()` reports attempts, work and budget.
- Lexer failures are fatal. Text the lexer cannot read ends the stream at
  a `LEX_ERROR` token, which nothing matches, and the EOF the lexer hands
  out after it is never treated as the end of the input
  (`INPUT_DOES_NOT_LEX_MESSAGE`). A lexer error, a source whose offset
  runs backwards, the attempt cap and the budget all fail the whole parse.
- A lazy parser is single-use (`LAZY_PARSER_REUSED_MESSAGE`) and refuses
  pre-parse hooks, which need every token up front
  (`LAZY_PRE_PARSE_HOOKS_MESSAGE`).
- Tests: `tests/relex.rs` (22: re-reading, negative controls without the
  rule and from a token vector, parity with the token-vector parser,
  undo through alternatives, lookaheads and separators, memo invalidation
  and restoration, the reading cache, `LEX_ERROR` and stopped-EOF handling,
  the `>>` splitter, the attempt cap, linear scaling, two budget attacks,
  and an ES2025 corpus file far inside the budget) and 5 unit tests in
  `token_source`.
- Re-lexing relies on the lexer's scan cache (lexer crate, F12 phase 2b):
  the token source charges the characters each token consumed, which is
  only the true cost if the lexer never repeats a scan. New test
  `re_lexing_never_rescans_text_the_lexer_already_scanned` (a 102 KB
  input whose `"` sits behind a failing 100,000-char string scan: 9.2 s
  in a debug build without the cache, 0.14 s with it), run plain, behind a
  `TEMPLATE_HEAD` whose template group the grammar lacks, and behind a
  `push` to an undeclared mode.

### Security — never consume an F12 `LEX_ERROR` token

- The lexer's one-token-at-a-time API (`GrammarLexer::next_token_in_mode`)
  turns text it cannot lex into a token whose `type_name` is `LEX_ERROR`
  (`lexer::grammar_lexer::LEX_ERROR`), so a parse fails only if it needs
  that text. A `Literal` element matched tokens by value alone, so with
  `enum` reserved, es2025's `x.enum` would have parsed with the error token
  standing in for the keyword `"enum"`. `Literal` elements, token
  references (even one named `LEX_ERROR`) and the `@asi` closer check
  (`token_has_type`) now refuse a `LEX_ERROR` token.
- New suite `tests/lex_error_tokens.rs` (3 tests, one a positive control).

### Security — fail-closed depth exhaustion (LGE-PARSER-DEPTH)

- `GrammarParser::parse` now fails the whole parse once the recursion-depth cap
  (`with_max_depth`) has been hit, even when the entry rule matched through a
  lenient later alternative, optional, repetition or negative lookahead.
  Previously the sticky `depth_exceeded` flag was consulted only when the entry
  rule returned `None`, so hostile nesting could steer PEG ordered choice into a
  different, looser parse that was returned as `Ok`.
- New `DEPTH_EXCEEDED_MESSAGE` constant and `GrammarParseError::is_depth_exceeded()`.
- `GrammarParser::new` still defaults to unbounded depth (documented); callers
  parsing untrusted input opt in with `with_max_depth`.
- **Provable-failure pre-check at the cap.** Strict fail-closed depth alone
  lowered each grammar's usable nesting by the depth of its deepest failing
  exploratory probe (e.g. `proc_call = NAME "(" [ actual_params ] ")"` on
  `pick()` probes `actual_params` at `)`, ~13 frames down an expression
  ladder, before failing). When `depth >= max_depth`, `parse_rule` now answers
  exactly what an unbounded parse would, WITHOUT setting the sticky flag, if
  it can prove the refused rule fails or is already decided: (a) a memo hit
  for `(rule, pos)` replays the cached result; (b) a `(rule, pos)` already in
  progress is left recursion and yields `None`; (c) the rule is non-nullable
  and the current token matches none of its FIRST-set leaves (matched with the
  engine's own `Literal`/token matchers, so newline skipping, the String
  guard and `>>` splitting behave identically). Rules that are nullable or
  start with a lookahead, adjacency predicate or `@asi` have no FIRST set and
  are always refused. FIRST sets are computed only when `with_max_depth` is
  called, so uncapped parsers pay nothing. The check never says "would
  succeed" on its own, so it cannot change a parse into a different success.
  Soundness fixes from the security review: FIRST of a separated repetition
  includes the separator when its element is nullable (`{ [ "n" ] // "," }+`
  can start with `,`); rules on, or whose first-position reference closure
  reaches, a prefix-reference cycle (left recursion through nullable prefixes)
  never get a FIRST set, because skipping them would change which memo
  entries the left-recursion cut leaves behind (precise version, not a
  whole-grammar switch); the FIRST fixpoint compares results as sets (it could
  previously chase a mere permutation forever); FIRST sets are computed lazily
  on the first cap hit and a FIRST miss is memoised as a failure.
  Downstream headroom tests were re-measured: most grammars recovered their
  pre-fail-closed boundaries exactly; algol `if/then/else` 120 -> 115,
  `begin/end` 45 -> 44 and mosaic list nesting 83 -> 82.
- Regression tests: a differential property test (random grammars and
  inputs: a capped parse is the depth error or identical to the uncapped
  one), `[ deep ] soup` and `!deep soup` fail-closed cases, an
  empty-optional probe exactly at the cap, and a no-depth-leak test.
- The default `max_depth` is unchanged (unbounded).

### Added — `@asi(T, C…)` automatic insertion (F11, LANG84 E6)

`GrammarElement::AutoInsert` is evaluated at the cursor without moving it. It
finds the next token exactly as the adjacency predicates do. It succeeds when
any of these holds:
- a line break precedes that token: a newline flag, a stepped-over
  `NEWLINE`, or a significant `NEWLINE` as the next token;
- the token is one of the closers, matched as a token reference matches;
- the input has ended.

On success it adds a synthetic token:
- `type_`/`type_name` as `GrammarLexer` would give `T`;
- an empty `value`;
- the next token's line and column;
- `flags: Some(TOKEN_SYNTHETIC)` and `cv: None`.

On failure it records no expectation. ECMAScript's "offending token"
condition comes from PEG ordering, so `a ⏎ (b)` stays a call.

- **Spans skip synthetic tokens.** A statement ends at its last written
  token, and a node holding only synthetic tokens has no span.
- **Budget.** A finished tree may hold at most one synthetic token per input
  token, EOF included. More fails with "automatic insertion budget
  exceeded". The count walks each distinct shared node once. It runs only
  for grammars that contain `@asi`, so every other grammar pays nothing.
  The budget error does not read `current()`, so a stream with no tokens
  at all (one that a hook supplies) reports the error instead of
  panicking. Both points came from the security review.
- **Tests.** `tests/auto_insert.rs` has 17 tests: the truth table, a written
  `;` winning, the error left unchanged, the token's fields, a custom `T`,
  spans, `a ⏎ (b)`, restricted `return` and postfix `++`, a
  newline-significant grammar, lookahead, repetition, the budget,
  hand-built streams, an empty stream, and a compiled-grammar fixture round trip.

### Fixed — a parse tree whose owned copy would explode is refused

The packrat memo shares nodes, so a grammar of stacked zero-width rules
(`z1 = [ X ] ; z2 = z1 z1 ; … z40 = z39 z39 ;`) matched the empty input with 40
shared nodes whose owned copy has 2⁴⁰ nodes: `to_grammar_node` never finished.
Before copying, `parse` now counts the expanded size with
`expanded_tree_size`, which is linear in the distinct nodes, non-recursive,
memoized, saturating and stops at the limit. It fails with "parse tree too
large: N nodes for M input tokens" when the size passes
`MAX_TREE_NODES_PER_TOKEN` (64) × (tokens + 1), floored at
`MAX_TREE_NODES_FLOOR` (65,536). Across 3,142 parses in the test suites of 22
grammar crates, the largest real tree had 10.3 nodes per token (a 6× margin; 64 rather than 256 after the security review, to bound what a crafted grammar can allocate). Tests:
`an_exponentially_shared_empty_tree_is_refused_before_copying` (rejected in
well under a second) and `a_small_shared_empty_tree_still_parses`.

### Fixed — repetitions with a body that matches nothing no longer hang

`{ }`, `{ }+` and `{ x // sep }` now stop after an iteration that succeeded
without moving the cursor or splitting a `>>` token, undoing that iteration.
Before, a body that can match empty (`{ [ NAME ] }`, `{ @space_before | NAME }`,
`{ p }` with `p = @space_before`) repeated forever, and through memo hits on a
rule body grew the tree until memory ran out. `GrammarParser::new` does not
validate, so the engine itself now guarantees termination. Parses that
terminated before are unchanged (such an iteration was always followed by an
identical one). This also covers the C# grammars' nullable `switch_block`
body. New `tests/repetition_progress.rs` (4 tests): the security review's
probe grammars, `{ }+` and separated forms, ordered-choice results, and a
`>>` split still counting as progress.

### Added — token-adjacency predicates (F11, LANG84 E6)

`GrammarParser` evaluates the new `GrammarElement::AdjacencyPredicate`
(`@space_before`, `@no_space_before`, `@newline_before`, `@no_newline_before`,
`@space_after_next`, `@no_space_after_next`) as a zero-width condition on the
next token's gap flags. This expresses Ruby's `f -1` versus `f - 1` and
ECMAScript's `[no LineTerminator here]` directly in `.grammar`.

- The next token is found the way token matching finds it: when newlines are
  insignificant, `NEWLINE` tokens in front of it are stepped over and count as
  a line break. Past the end, EOF (unflagged) stands in.
- Predicates never move the cursor or add children, and a failing predicate
  records no expectation, so error messages and error tokens are unchanged.
- They work under `[ ]`, `{ }`, alternation and `&`/`!`. They read only the
  tokens at the cursor (one more for `_after_next`), so the packrat key
  `(rule, position)` still determines every result.
- They do not make a grammar newline-significant.
- New `tests/adjacency_predicates.rs` (13 tests): Ruby `f -1` / `f - 1` /
  `f-1` in all three F11 spellings, ECMAScript `return` and postfix `++` with
  newlines skipped and with `NEWLINE` tokens, a newline-significant grammar,
  lookahead and repetition, trailing predicates, EOF, memo reuse after a
  failed predicate, unchanged errors, hand-built tokens, and a compiled-grammar
  round trip through the checked-in fixture `tests/fixtures/adjacency_compiled.rs`.

### Fixed — the packrat memo copied every subtree once per enclosing rule

`GrammarParser` memoised each successful `(rule, position)` by cloning the
matched subtree, and cloned it again on every hit. A node was therefore stored
once for each rule above it that matched, and grammars with long precedence
chains paid for that many times over: a 3.2 MB JavaScript file
(test262 `staging/sm/String/string-upper-lower-mapping.js`) allocated about
35 GB and killed CI.

The parse now builds a private, reference-counted tree (`BuiltNode`); the memo
and the parent share one node, so a store or a hit copies a pointer.
`parse()` converts the finished tree into the public `GrammarASTNode` once,
computing spans bottom-up from the children instead of re-walking each
subtree. Rules are looked up through one shared `RuleInfo` (body, name,
memo index), so entering a rule no longer clones its grammar-element tree.

Measured on that file's array literal (release build): 235 KB went from
2.1 GB peak and 1.75 s to 199 MB and 0.26 s; the whole 3.2 MB file now
parses in about 3.1 GB and 4.5 s. The public AST, and every tree it produces,
are unchanged.

## [0.4.5] - 2026-08-25

### Fixed — `find_nodes`/`collect_tokens` uncontrolled recursion (CWE-674)

Both `find_nodes` and `collect_tokens` are public entry points that accept
any caller-constructed `GrammarASTNode` — not only trees produced by
`GrammarParser::parse`'s own depth-capped recursion (e.g. at least one
`-to-semantic-ir` frontend's `compile()` works directly with a raw
`GrammarASTNode`). Their previous recursive implementations had no depth
limit of their own: a pathologically deep hand-built tree handed straight
to either function could overflow the *native* call stack, an
uncatchable crash no `Result` could report — flagged during
`/security-review` on the `java-to-semantic-ir` crate (which worked
around the gap locally with its own depth-guarded `collect_bounded`
rather than fixing the shared helper, since a signature/behavior change
here needed its own separately-considered PR).

Rewrote both as iterative traversals using an explicit heap-allocated
stack instead of the native call stack, with no depth limit needed at
all — the stack is bounded only by available memory, not the fixed
native thread stack size. `find_nodes` uses a plain stack of node
references (matching order doesn't depend on interleaving with token
siblings); `collect_tokens` uses a stack of child-slice iterators instead,
since token results must interleave correctly with descending into
nested nodes — a `children` list mixes `Token` and `Node` entries in
source order, so each node's remaining children need to resume exactly
where they left off after a nested node's own subtree is fully drained.
Both preserve the exact traversal order (and therefore output) of the
original recursive versions.

**Public API unchanged**: both functions keep their existing
`Vec<T>`-returning signatures — no `Result`, no new depth-cap parameter,
no breaking change for any of this shared engine's ~100 downstream
consumers. This was the deciding factor over an arbitrary depth-cap
approach (which would need a signature change to report "gave up").

**Caught by `/security-review`, fixed before this landed**: the first
version of this fix made the *traversal* iterative but left
`find_nodes`'s own `results.push(current.clone())` calling
`GrammarASTNode`'s derived `Clone` — which is itself exactly as
recursive as the traversal just fixed, walking the same nested
`Vec<ASTNodeOrToken>` structure. Matching a rule name near the *root* of
a deep tree (an ordinary usage pattern — searching for an ancestor or
wrapper rule, not only a deeply-buried leaf) silently reopened the same
native-stack-overflow the rewrite exists to close, just moved from the
traversal into the clone. Fixed with a new `clone_node_iterative` helper:
a post-order deep clone using an explicit stack of "still assembling
this node's cloned children" frames instead of the native call stack, so
depth is bounded only by available memory here too. `collect_tokens`
needed no equivalent fix — it only ever clones `Token`, a flat struct
with no nested `GrammarASTNode`, so its clones are already O(1)
regardless of tree depth.

New tests: traversal-order correctness (pre-order for `find_nodes`,
source-order-preserving-across-nested-nodes for `collect_tokens`), type
filtering, and a regression guard building a 50,000-level-deep hand-built
tree on a default-stack thread that specifically matches the *root* (not
just a shallow leaf, which the first version of this test did and which
would have silently passed despite the clone-recursion gap above) —
proving both functions, and the clone they now produce, are correct and
complete without overflowing.

**Found while writing that regression test, not fixed here**: merely
*dropping* a tree this deep also overflows the native stack, via
`GrammarASTNode`'s own compiler-generated recursive `Drop` glue —
entirely independent of `find_nodes`/`collect_tokens`. This is a real,
separate CWE-674-shaped gap (any public entry point that ends up holding
a caller-constructed deep tree is exposed, not just these two functions),
logged as its own follow-up rather than bundled into this fix or
silently hidden by shrinking the regression test's depth. The test works
around it with `std::mem::forget` on the trees it builds.

**Also found by `/security-review` (round 2), also not fixed here**:
`walk_ast`/`walk_node` — a third public traversal over the same untrusted
`GrammarASTNode` trust boundary, used by language packages for cover-
grammar rewriting and desugaring — is still fully recursive, three ways
over (direct self-recursion, the same recursive-`Clone` pattern this
change fixed in `find_nodes`, and a recursive `PartialEq` comparison to
detect whether a subtree changed). Reproduced empirically with a
200,000-level tree. Not fixed here: it's untouched by this diff and its
fix is architecturally larger — an iterative rewrite needs to preserve
visitor `enter`/`leave` call ordering and node-replacement semantics, not
just re-derive a `Vec<T>`. Logged as its own follow-up.

## [0.4.4] - 2026-08-25

### Added — contextual `>>`/`>>>` token-splitting for nested generic-argument-list closers

C-family grammars (Java, C#) lex a run of consecutive `>` characters into a
single `RIGHT_SHIFT`/`UNSIGNED_RIGHT_SHIFT`-typed token — the same shape a
real `x >> 2`/`x >>> 1` shift expression uses — because a context-free
lexer cannot tell `Map<String, List<Integer>>`'s two adjacent closing `>`s
apart from an actual right-shift operator without knowing it's inside a
type-argument list. Only the *parser* has that context: it only ever asks
for a lone `GREATER_THAN` when closing exactly one generic-argument-list
level. `match_token_reference` now recognizes this specific situation —
`expected_type == "GREATER_THAN"` against an actual `RIGHT_SHIFT`/
`UNSIGNED_RIGHT_SHIFT` token whose value is a bare run of `>` characters —
and splits off one `>` as the match, writing the shorter remainder token
back into the token stream at the same position so the very next match
attempt sees it fresh. This is what lets `Map<String, List<Integer>>`
close both nesting levels from one merged `>>` token, one `GREATER_THAN`
at a time, and `Box<Box<Box<T>>>` close three levels from one `>>>`.
Deliberately narrow: only fires for that exact (expected, actual) pairing,
so grammars that don't share Java/C#'s token-naming convention (the vast
majority this shared engine also serves) never take the new branch at
all — confirmed inert for every other grammar in this repo.

**Backtracking correctness, found and closed by three rounds of
`/security-review`**: mutating `self.tokens[self.pos]` in place inside a
general backtracking PEG engine is unsound unless the mutation is
undone whenever the attempt that caused it is abandoned. Three real
issues surfaced, each fixed before this landed:

1. **Stale packrat-memo reuse** (round 1): the `memo: HashMap<(usize,
   usize), MemoEntry>` cache assumes the token stream never changes
   after parsing starts, so a cached rule result spanning the mutated
   position could be served stale after a split. First fixed with a
   full `self.memo.clear()` on every split.
2. **`clear()` is an algorithmic-complexity DoS** (round 2): the memo
   table grows with how much of the file has already been parsed, so a
   full clear on every split turns ordinary, non-adversarial Java/C#
   source with many nested-generic occurrences into roughly
   O(fileLength²) parsing — not just pathological input. Tightened to
   `retain`, dropping only entries whose recorded span reached the
   mutated position.
3. **The mutation itself was never undone on backtrack** (round 2,
   deeper finding): every other kind of "try, maybe fail, roll back" in
   this engine (`Sequence`, `Alternation`, `Repetition`, lookahead
   predicates, rule-level failure) restores `self.pos` alone, because
   until splitting existed, `self.pos` was the only mutable state an
   abandoned attempt could have touched. A failed `Alternation` arm (or
   a lookahead predicate documented as "consume no input") that
   triggered a split left the *mutated* token behind for a sibling
   attempt expecting the original merged shape — silently corrupting an
   otherwise-unrelated parse, demonstrated with a minimal synthetic
   grammar. Fixed with a new `split_undo_log: Vec<(usize, Token)>` and a
   `Checkpoint { pos, undo_len }` pair (`checkpoint()`/`restore_to()`)
   that every backtracking site in `match_element` and
   `parse_rule_inner` now uses instead of a bare `self.pos` save/restore,
   so an abandoned attempt undoes the token mutation too, via the same
   `set_token_and_invalidate_memo` helper the forward split uses (memo
   invalidation is symmetric: an entry cached *while* a token was split
   is just as stale, in the opposite direction, once the split is
   undone).
4. **Off-by-one in the invalidation boundary** (round 3, found via the
   above machinery on a real grammar, not the synthetic repro): a split
   deliberately does *not* advance `self.pos`, so a rule whose own last
   step *was* a split ends with `end_pos == pos` — the same signature an
   *ordinary* (non-split) rule has for "never touched `pos`." The
   original `entry.end_pos <= pos` keep-condition treated both cases
   alike, silently keeping a stale entry for the split-ending rule.
   Reproduced concretely: `class C { Map<String, List<Integer>> f; }`
   forces `class_body_declaration = method_declaration | field_declaration`
   to try `method_declaration` first (splitting `>>` while parsing the
   return type), fail at the missing `(`, and backtrack to
   `field_declaration` — the stale entry for the *inner* `List<Integer>`
   closer left one `>` unconsumed, breaking the retry. Fixed by dropping
   entries on `end_pos == pos` too (`entry.end_pos < pos` to keep).
5. **Out-of-bounds panic in the split write itself** (round 3): `current()`
   falls back to *reading* `tokens[len - 1]` once `self.pos` runs past
   the end of the stream, but the split branch *wrote* to
   `self.tokens[self.pos]` using the raw, un-clamped `self.pos` —
   indexing with an out-of-range value panics. Never observed through
   this repo's own Java/C# pipelines (both always append a trailing EOF
   token first), but `GrammarParser` is a public, reusable engine with
   no enforced "must end in EOF" precondition. Fixed by only attempting
   a split when `self.pos < self.tokens.len()` — splitting a token
   you're not genuinely positioned at doesn't make sense anyway.
6. **`restore_to` scanned the memo table once per reverted split, not
   once per backtrack** (round 3): a single abandoned deeply-nested
   attempt (bounded by a frontend's own `max_depth`) could multiply the
   already-accepted per-split `retain` cost by however many layers it
   unwound. Fixed by reverting all the batch's tokens first (each a
   plain O(1) index write), tracking the smallest position touched, then
   issuing exactly one `retain` call against that minimum — `retain`'s
   effect is monotonic in its threshold, so invalidating once against
   the smallest touched position produces the same result as the
   per-entry version, in one scan instead of up to `max_depth` of them.

New tests: three synthetic-grammar unit tests in `parser` itself —
two reproduce the round-2 finding directly (a failed `Alternation` arm
and a `PositiveLookahead`, each undoing their own split), one reproduces
the round-3 out-of-bounds panic (a token stream with no trailing EOF).
In both `coding-adventures-java-parser` and `coding-adventures-csharp-parser`:
two- and three-level nested generics parse and produce the expected
number of `type_arguments`/`type_argument_list` nodes; a real `>>`/`>>>`
shift expression still survives as a single, unsplit token; a nested
generic and a real shift expression coexisting in one file don't corrupt
each other; 300 scattered nested-generic field declarations in one file
(600 closer-splits) still parse correctly; and (java-parser only, the
round-3 memo-boundary repro) a class-body field with a nested generic
survives the `method_declaration`-vs-`field_declaration` backtrack.

## [0.4.3] - 2026-08-03

### Fixed — `GrammarElement::Literal` matched a `String` token by its content, not just an operator lexeme

`GrammarParser::parse_element`'s `Literal` arm compared ONLY `token.value`
against the literal text, ignoring `token.type_` entirely:
`if self.current().value == *value`. A `Literal` element exists to match
an operator/keyword LEXEME by its spelling — the "the parser dispatches by
value" trick many downstream grammars (Ruby's comparison/logical
operators, among others) use for tokens the lexer leaves on a catch-all
type rather than giving a dedicated `TokenType`. But `TokenType::String`
carries arbitrary user-supplied string-LITERAL CONTENT, not a lexeme — a
Ruby program containing a string literal whose content happened to equal
an operator spelling (`foo(1, "*")`, `x = "&&"`, `"hello".ljust(8, "*")`)
had that STRING TOKEN silently swallowed by an unrelated `Literal`
element (in Ruby's case, `call_arg`'s `[ "*" | "**" | "&" ] expression`
splat-marker alternative), leaving the rest of that grammar rule with
nothing to match — a confusing parse failure (or a hard panic in a
panic-on-parse-error caller) for a perfectly ordinary program.

Fixed by excluding `TokenType::String` from `Literal` matching. This is a
pure narrowing of what `Literal` can match — no grammar's `Literal`
element is ever intended to match arbitrary string-literal content, so
the fix can only correct previously-wrong matches, never reject a
previously-correct one. Verified against the full downstream consumer set
(~130 crates depend on this `parser` crate transitively) via
`cargo test --workspace` (excluding pre-existing, unrelated
platform-gated build failures on this host) with zero new test failures.

`parser` 0.4.2 -> 0.4.3.

## [0.4.2] - 2026-07-13

### Fixed — packrat memo / left-recursion-guard hot path no longer allocates a `String` per lookup

`GrammarParser::parse_rule_inner` looked up and inserted into its packrat
`memo` cache and its `in_progress` left-recursion guard via a
`format!("{},{}", rule_idx, pos)`-allocated `String` key — on *every* rule
attempted at *every* token position, for every grammar built on this crate
(flagged as follow-up work in `wolfram-parser`'s own `MAX_RULE_DEPTH` doc
comment, since Wolfram's dense rule-chain grammar makes the hot-path cost
most visible there, but the cost applied to all ~130 downstream consumers
equally). Changed both `memo: HashMap<String, MemoEntry>` and
`in_progress: HashSet<String>` to key on a plain `(usize, usize)` tuple
instead — no allocation, and hashing/equality on two `usize`s rather than a
formatted string.

Also fixed `record_failure`'s furthest-expected-position tracking, which
allocated `expected.to_string()` on *every* call just to check
`!v.contains(&expected.to_string())` — including the overwhelmingly common
case where the expectation was already recorded and nothing new needed to
be pushed. Changed to `!v.iter().any(|s| s.as_str() == expected)`, which
compares against the existing `&str`s directly and only allocates once a
push is actually needed. Added `test_furthest_failure_expectations_are_deduplicated`
to lock in that the dedup behavior itself (not just its allocation cost)
stayed exactly the same.

Purely an internal-state change — `memo`, `in_progress`, and
`record_failure` are all private; no public API changed, and every
existing test (this crate's own 41, plus a downstream sample across
`wolfram-parser`/`macsyma-parser`/`apl-parser`/`j-parser`/`matlab-parser`/
`ruby-parser`/`python-parser`, ~400 tests total) passes unchanged.

## [0.4.1] - 2026-06-30

### Fixed — recursion-depth guard is now OPT-IN (default is unlimited)

0.4.0 turned the guard ON for **every** caller by defaulting `new()` to
`DEFAULT_MAX_RULE_DEPTH` (128). That global default cap is unsound: **rule-chain
depth ≠ source-nesting depth**. A rich grammar spends many rule-frames per
source-nesting level, so any single cap low enough to sit below the native-stack
overflow point on the default stack (~200 frames) rejects legitimate *moderate*
nesting on richer grammars — and it also preempts frontends that already guard
themselves on an enlarged stack.

Two downstream consumers broke under the 0.4.0 default cap:

- **wolfram-runtime** — `moderate_nesting_still_evaluates` parses 40 legitimate
  nested parens; the Wolfram grammar spends ~30 rule-frames per paren, so 40
  parens ≈ 1280 frames tripped the 128 cap → a real regression.
- **python-to-semantic-ir** — its deep-nesting tests deliberately run the parse
  on a 64 MiB worker stack so the *lowerer's* own 256-level depth check is what
  fires; the parser's 128 cap preempted it with a different error.

**Fix:** `new()` now defaults `max_depth` to `usize::MAX` (unlimited),
restoring 0.4.0-pre behaviour for every existing frontend. The guard is opt-in:
callers that parse untrusted input on the default stack dial it in with
`.with_max_depth(DEFAULT_MAX_RULE_DEPTH)`. (closurec opts in at its ASI parse
sites — see `coding-adventures-javascript-parser`.) `DEFAULT_MAX_RULE_DEPTH`
stays as the recommended value for opt-in callers; its doc no longer claims to
be "far above any real program's nesting" for *all* grammars (only for the
JS-shaped grammars that opt in).

## [0.4.0] - 2026-06-30

### Fixed — recursion-depth guard against native stack overflow (DoS)

`GrammarParser`'s recursive descent (`parse_rule` → `match_element` →
`parse_rule` for nested rule references) previously had **no bound on nesting
depth**. The existing left-recursion guard (`in_progress`) only breaks *left*
recursion; it does nothing for deep *right* recursion / nesting such as
`((((…))))` or `[[[…]]]`, where every extra layer is a fresh `(rule, pos)`
pair the memo never short-circuits. Sufficiently deep input therefore recursed
once per layer and **overflowed the native thread stack** — an *uncatchable*
process abort, not a recoverable error. Because every SIR frontend
(twig / ruby / python / javascript) reaches this parser through its public
entry, a few-hundred-deep nested literal could crash the host process *before*
the frontend's own source-level depth checks could fire.

The parser now tracks recursion depth and refuses to descend past a cap,
returning a clean, recoverable `GrammarParseError`
("input nests deeper than the supported limit (N)") instead of overflowing.

- Added a `depth` counter to `GrammarParser`, incremented on entry to
  `parse_rule` and decremented on exit via a thin wrapper around the
  (renamed) memoizing core `parse_rule_inner`, so the count is exact across
  all of the inner function's early-return paths (memo hit, left-recursion
  break, success, failure).
- Added `pub const DEFAULT_MAX_RULE_DEPTH: usize = 128`. The cap was chosen
  empirically: this implementation overflows the default ~2 MiB thread stack
  somewhere around depth ~200 in a debug build (release frames are smaller,
  so the overflow point only rises), and 128 trips the clean error with
  comfortable margin *below* that on the default stack — while sitting at 2×
  the SIR frontends' source-level `MAX_PAREN_DEPTH` (64), far above any real
  program's nesting. No real input is rejected; every existing test and every
  dependent language parser passes unchanged.
- Added `GrammarParser::with_max_depth(usize) -> Self` (builder-style) to
  override the cap, primarily for cheap, deterministic depth-guard testing.
- 4 new regression tests in `grammar_parser::tests`:
  - `test_deeply_nested_input_returns_error_not_overflow` — 5000 nested parens
    on a 32 MiB worker thread returns the depth-limit `Err`, never crashes.
  - `test_default_cap_trips_before_overflow_on_default_stack` — proves the
    default cap fires *before* native overflow on a default-stack thread.
  - `test_nesting_up_to_cap_still_parses` — input within the cap parses
    identically (no-regression half of the contract).
  - `test_low_cap_trips_depth_guard` — a lowered cap trips on shallower input
    with the precise depth-limit message.

No change to behaviour for any input that nests below the cap (i.e. every real
program and every existing test): public AST shape, error messages for genuine
syntax errors, memoization, and left-recursion handling are all unchanged.

## [0.3.1] - 2026-06-29

### Changed — adapt to `lexer::Token` gaining a `cv` field (CLOC27 P1)

`GrammarParser` and `Parser` internal `Token` construction (including test
helpers) now set `cv: None`. Mechanical adaptation to `lexer` 0.7.0; no public
API or behaviour change (all parser tests pass unchanged). Also reconciles the
crate version with this changelog's numbering.

## [0.3.0] - 2026-04-04

### Added
- `GrammarASTNode` position fields: `start_line`, `start_column`,
  `end_line`, `end_column` (all `Option<usize>`) — computed from the
  first and last leaf tokens in the node's children.
- `compute_node_position`, `find_first_token`, `find_last_token` —
  helper functions for AST node position computation.
- `ASTVisitor` trait with `enter`/`leave` callbacks for AST traversal.
- `walk_ast(node, visitor)` — depth-first walk with enter/leave phases;
  visitor callbacks can return replacement nodes.
- `find_nodes(node, rule_name)` — collect all nodes matching a rule name.
- `collect_tokens(node, type_filter)` — collect all tokens in depth-first
  order, optionally filtered by type name.
- `match_element` arms for new `GrammarElement` variants:
  - `PositiveLookahead` — succeeds without consuming input if inner matches.
  - `NegativeLookahead` — succeeds without consuming input if inner fails.
  - `OneOrMore` — matches one required then zero or more additional.
  - `SeparatedRepetition` — matches element { separator element } pattern.
- `element_references_newline` updated for new variants.
- New exports from `lib.rs`: `ASTNodeOrToken`, `ASTVisitor`, `walk_ast`,
  `find_nodes`, `collect_tokens`.

## [0.2.0] - 2026-03-23

### Added

- `GrammarParser::new_with_trace(tokens, grammar, trace: bool)` constructor
  - When `trace = true`, emits a `[TRACE]` line to stderr for every grammar
    rule attempt, showing the rule name, token index, token type and value,
    and whether the rule matched or failed
  - Format: `[TRACE] rule '<name>' at token <index> (<TYPE> "<value>") → match|fail`
  - Trace output goes to stderr so it does not pollute parser return values
  - `new()` is now a thin wrapper over `new_with_trace(..., false)` (no behaviour change)
- Added `trace: bool` field to `GrammarParser` struct
- 4 new unit tests for trace mode in `grammar_parser::tests`:
  - `test_trace_mode_parse_succeeds` — trace does not affect parse correctness
  - `test_trace_mode_no_panic_on_failure` — trace does not panic on bad input
  - `test_trace_mode_addition` — multi-token sequence works in trace mode
  - `test_trace_false_same_as_new` — `new_with_trace(false)` == `new()`

## [0.1.0] - 2026-03-19

### Added

- `ast` module with `ASTNode` enum: `Number`, `String`, `Name`, `BinaryOp`, `Assignment`, `ExpressionStmt`, `Program`.
- `parser` module with hand-written recursive descent parser for a Python subset:
  - Arithmetic expressions with operator precedence (`*`/`/` before `+`/`-`).
  - Parenthesized sub-expressions.
  - Variable assignments (`x = expr`).
  - Multi-statement programs with newline separation.
  - `Result`-based error handling with `ParseError` type.
- `grammar_parser` module with grammar-driven parser:
  - `GrammarParser` that reads rules from a `ParserGrammar` (from `grammar-tools`).
  - Backtracking support for alternation.
  - Handles Sequence, Alternation, Repetition, Optional, Group, RuleReference, TokenReference, and Literal grammar elements.
  - `GrammarASTNode` with `rule_name` and `children` (either nested nodes or tokens).
  - `is_leaf()` and `token()` helper methods on `GrammarASTNode`.
- Comprehensive test suite covering:
  - Expression parsing (addition, multiplication, precedence, parentheses).
  - Statement parsing (assignments, expression statements).
  - Multi-statement programs and blank line handling.
  - Error cases (unexpected tokens).
  - Grammar-driven parsing (single values, addition, chaining, alternation, optional, literals, groups).
  - Integration tests using the lexer to tokenize source code before parsing.

## [0.1.1] - 2026-03-23

### Fixed

- **`match_token_reference` custom type disambiguation**: tokens with a `type_name` set (e.g. `IDENT`, `VARIABLE`, `FUNCTION`) would previously match any token reference whose grammar name maps to `TokenType::Name` as a fallback — because `string_to_token_type` returns `Name` for unknown names. For example, an `IDENT` token would match a `VARIABLE` reference even though they are different grammar-level types. The fix: when `expected_type` maps to `Name` but is not literally `"NAME"`, and the current token already has a specific `type_name`, reject the match unless `type_name == expected_type`. This enables grammar rules like `rule = at_rule | qualified_rule` to correctly dispatch on the leading token type rather than collapsing all `Name`-typed tokens into the first alternative.

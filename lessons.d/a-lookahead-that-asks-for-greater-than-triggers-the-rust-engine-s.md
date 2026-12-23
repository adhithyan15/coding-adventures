---
category: Compiler / VM / language pipeline
---

# A lookahead that asks for GREATER_THAN triggers the Rust engine's in-place >> split, so a backtracking scan must refuse merged closers

**What happened.** The ts5.8 type argument scan, `call_type_arguments_ahead`,
was added so that comparisons fail fast (see the lesson on speculative PEG
rules that start again inside their own attempt). It closed each `<` level
with a bare `GREATER_THAN`. The Rust grammar engine, alone among the ports,
splits a `>>` or `>>>` token in place when the grammar asks for
`GREATER_THAN` there; that is how it lets `Map<K, List<V>>` close two levels.
Each split, and each undo of one in `restore_to`, runs `memo.retain` over the
whole memo table, so its cost grows with how much has been parsed. The scan
is speculative and backtracks on every comparison, so an ordinary shift was
enough to trigger it:

- a list of 16,000 `a < b >> c` took 57 s in a release build, against 1.6 s
  for `a < b`; the cost was quadratic;
- `f<a<b>>(` nested twelve times took 70 s; the cost was exponential.

Python and Go never split, so their trees and timings were fine. The
problem showed up only as a Rust timing. A security review found it
(MEDIUM, denial of service from ordinary JavaScript).

**What fixed it.** A closer rule that refuses merged tokens before it asks
for `>`:

```
type_scan_close = !RIGHT_SHIFT !UNSIGNED_RIGHT_SHIFT GREATER_THAN ;
```

The rule is used for every `>` in the scan, including the flat `>` inside
bracketed groups. The negative lookaheads only match token types and never
split, so the engine never meets a `>>` while it expects `>` inside the
scan. In every other port the rule means exactly `GREATER_THAN`. Afterwards
the same inputs took 1.8 s and 13 ms. As a side effect, Rust now reads
`f<A<B>>(x)` as comparisons, like the other ports.

**Do this.**
- A shared engine can have context-dependent token rewriting (here, the
  `>>` split). A grammar rule that is tried speculatively, such as a
  lookahead, a scan or an ordered-choice arm that usually fails, should not
  ask for a token that triggers that rewriting. Guard the request with
  negative lookaheads for the merged tokens, or match the merged tokens
  explicitly first.
- Grammar changes pass through every port, so check the slowest engine,
  not only the reference port. Time an ordinary-code input of 10,000 or
  more items in Rust release: a list containing the operator the engine
  rewrites (`a < b >> c`), and the same token nested a dozen times.
- If the engine does not expose a rewrite count, test two things: the
  compiled grammar's structure (the scan's only `GREATER_THAN` sits behind
  both lookaheads), and a relative cost bound (a shift list against a plain
  list of the same length). Run each test against the old grammar first to
  confirm that it fails.

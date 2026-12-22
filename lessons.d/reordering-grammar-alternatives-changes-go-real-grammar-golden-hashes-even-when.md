---
category: Compiler / VM / language pipeline
---

# Reordering grammar alternatives changes Go real-grammar golden hashes even when trees are identical, because memo hits carry zero positions

**What happened.** #22207 reordered `assignment_expression` in
`ts5.8.grammar`. `code/packages/go/parser`'s `TestGoldenTypeScript` reads that
file from disk, and every `ok` line for a source that parsed before kept its
node and token counts but changed its hash. A temporary test that parsed the
golden sources with the old and the new grammar and printed both trees found
the same rules, children and tokens. Only positions differed: in the Go
engine a memo hit is a fresh node with zero `StartLine`/`EndLine` (see
"MEMO HITS ARE DISTINCT NODES" in `compiled.go`), and the new order replays
`conditional_expression` and `left_hand_side_expression` from the memo where
the old order parsed them. `canonDump` also aliases shared child slices, so
the hash reflects which subtrees were replayed.

**Do this.**
- A grammar edit that moves alternatives can change the golden even with no
  tree change. Before running `GOLDEN_UPDATE=1`, dump the old and new trees
  for each changed line and diff them (positions aside), so the update is
  explained, not assumed.
- Don't compare positions on nodes that can come from the memo across
  grammar versions; they are not stable in the Go port.

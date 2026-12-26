---
category: Compiler / VM / language pipeline
---

# A speculative PEG rule that can start again inside its own attempt nests as deep as a flat list is long, so guard it with a flat lookahead and test long lists

**What happened.** Slice B1 of #21879 let ts5.8.grammar try type arguments
after any member expression: `member_expression [ type_arguments ] arguments`.
In `f(a < b, a < b, a < b, ...)` the parser tried `<b, a<b, a<b, ...` as a
type argument list. Inside it, each later `a<b` was a type reference that
tried type arguments of its own, nested inside the one before, and the whole
attempt failed only at the `)`. A flat list therefore used one more level of
rule depth per item: Python hit its recursion limit at 32 comparisons, Rust's
depth cap at about 20, Lua's stack between 4,000 and 5,000, and
`a < a < a < ...` did the same. The B1 tests used short inputs, and the corpus
check passed because real code rarely has 30 comparisons in one list.

**What fixed it.** A lookahead in front of every expression-context type
argument list, `&call_type_arguments_ahead`. It reads the tokens after `<`
flat, with a fixed number of `<`...`>` levels (four) as separate rules, and
needs a `>` followed by `(`. A comparison fails the check after at most four
levels, so the depth no longer follows the length of the list. A lookahead
adds no node, so every tree stayed the same.

**Do this.**
- When a rule is tried speculatively and can start again inside its own
  attempt (type arguments inside type arguments, a pattern inside a
  pattern), ask what input makes each attempt nest inside the last one. A
  flat list or a chain of the trigger token is the usual answer.
- Guard such a rule with a lookahead that cannot recurse into itself
  without limit: read flat, or unroll a fixed number of levels as separate
  rules.
- Test flat lists and chains of 50, 200 and a few thousand items in every
  port, as each port has a different limit (rule depth cap, recursion limit,
  native stack). Check that each test fails on the unguarded grammar.

---
category: Security boundaries
---

# A pre-parse budget must bound what the parser will allocate, not what valid input would contain

**What went wrong.** The microbenchmark report codecs (Java and Kotlin) moved from
Jackson's streaming reader onto the in-repo `json-value` package. json-value
tokenizes the whole text into a list before parsing it. To keep a hostile 4 MB
report from exhausting the heap, a linear pre-scan counted the *values* the text
would hold and refused anything over the 65,536-node budget.

That count is exact for valid JSON, and the tests only fed it valid-shaped input
(`[1,1,1,...]`). But invalid text is the attacker's choice. Four million commas
count as one value, and so do `1 1 1 ...` or `"a""a"...`. Such input passed the
pre-scan, and the lexer then built millions of tokens before the parser rejected
the text. A security review reproduced an `OutOfMemoryError` at `-Xmx256m`. The
error also slipped past the `IllegalArgumentException` mapping that callers rely
on.

**The fix.** The same pass now also counts tokens: each string, each structural
character and each run of other non-space characters. It refuses more than five
tokens per budgeted value, which is the most valid JSON needs: a key, `:`, both
brackets of an empty container, and `,`.

There is now a negative-control test with token-dense invalid inputs. It fails
when the token bound is switched off.

**The first fix was incomplete.** It treated each run of other characters as one
token. A re-review then showed that the lexer splits `truetrue...` or `1-1-...`
into millions of tokens. Each run is now checked against the JSON literal
grammar as soon as it ends, so the token count really matches what the lexer
builds.

That test also needed a second look. On a large test heap, json-value refuses
those inputs itself, with the same message. So the test now also asserts that
the exception has no cause. The pre-scan throws without a cause, while the
parser path wraps a `JsonValueError` as the cause. With the literal check
switched off, the test fails.

**What to do differently.**

- **Measure the next stage's cost.** When a pre-scan guards a later stage, bound
  the quantity that stage allocates (tokens for a lexer, nodes for a tree), not
  the quantity a well-formed document would have.
- **Test with invalid input.** Write the negative control with input that is
  invalid but expensive, not only with input that is valid but too large.
- **Run the control with the guard switched off.** Make the test prove which
  layer refused the input. A later layer may refuse the same input with the same
  message on a big heap, so a test that passes with the guard off proves
  nothing.
- **Recheck limits when swapping a streaming parser for a whole-document one.**
  Limits that held for the streaming parser, which failed fast, may not hold any
  more.

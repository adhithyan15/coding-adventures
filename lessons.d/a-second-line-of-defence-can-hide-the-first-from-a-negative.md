---
category: Testing & coverage
---

# A second line of defence can hide the first from a negative control

The lazy grammar parser refuses a `LEX_ERROR` token in literals and token
references (first line), and its end check refuses a parse whose stream did
not end at a real EOF (second line). The negative control that removed only
the literal refusal changed no test result: every test that fed `a @` to the
parser still saw a failure, now from the end check instead of the refusal.

A negative control that removes one layer of a layered defence passes
silently whenever another layer covers the same inputs. That is the defence
working, but it means the first layer is untested: a later change could
delete it and nothing would notice.

Fix: pin what each layer does, not just "the parse fails". The new test
requires the failure AT the `LEX_ERROR` with the usual "Expected ..." error
naming the bad text, and not `InputDoesNotLexError`. Removing either refusal
now fails it, and removing the end check fails a separate test that forces
the cursor past a stream ending in a `LEX_ERROR`.

The same pass found a guard whose removal changed only a count nobody
asserted (the per-element work charge). Run the negative controls for every
guard, and treat "no test failed" as a missing test, not as a weak guard.

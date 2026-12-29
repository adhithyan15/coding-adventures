---
category: Testing & coverage
---

# A check that skips the steps with no data passes over a link that carries none

The first fix for a smoke test that passed on a refusal judged only the steps
that had a reply (#24268). A write-only transport, and a serial connection with
no transport at all, read no reply, so the smoke test passed with nothing sent.
The tests used a write-only fake, so they passed too, asserting the bug.

A gate must require positive evidence for each step, and a missing answer is a
failure. Give the fake an answer, and test the fake that gives none.

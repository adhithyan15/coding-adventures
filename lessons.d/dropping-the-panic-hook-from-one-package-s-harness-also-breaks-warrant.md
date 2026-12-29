---
category: Testing & coverage
---

# Dropping the panic hook from one package's harness also breaks warrant-grammar tests that compare it byte for byte; run warrant-grammar's BUILD too

PR #22184 removed the hook line from `ct-compare`'s generated harness. Its own BUILD passed, but `warrant-grammar/tests/evidence.rs` compares that file byte for byte with the generator, whose prelude still emits the line, so CI failed. The fix ignores that one line in the test until the prelude drops it. Before pushing a change to any generated harness, run the `warrant-grammar` BUILD as well as the package's own.

# ADL-020.3b test-only file-origin resolution

Extends the `cfg(test)` dependency-closure preparation to map reached structured names to unique
accepted file/declaration references and check each accepted record against the kernel
environment. The provenance scan charges every row before retaining a reference and preserves
chain order. Inductive-family validation remains a later phase; production traversal, CLI/report
fields, and certificate behavior are unchanged.

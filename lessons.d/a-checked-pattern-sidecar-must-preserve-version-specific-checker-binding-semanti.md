---
category: Compiler / VM / language pipeline
---

# A checked pattern sidecar must preserve version-specific checker binding semantics instead of reclassifying the AST shape

When a language checker has legacy and current branches for the same AST constructor, a sidecar must record the branch's actual resolution, not infer a more intuitive classification from the parsed node. In Warrant V0, an `Option`/`Result` payload slot is bound using `as_binder().unwrap_or("_")`; a wildcard or nested constructor can therefore have an effective `_` binder while the original subtree remains unvisited. V1 recursively checks patterns, so `Some(_)` is a wildcard with no binder. Keep the exact source occurrence and expose only the facts the checker produced for that version. This prevents consumers from mistaking preserved syntax for checked semantics or changing legacy acceptance.

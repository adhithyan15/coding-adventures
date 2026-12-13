---
category: Compiler / VM / language pipeline
---

# The Mermaid flowchart parser panics on unsupported syntax and silently misreads subgraph and stadium shapes, so any consumer must contain panics and validate

**What was found** (while building the MD04 JSON bridge). `mermaid_parser::parse_any_mermaid` on a `flowchart`/`graph` is the tiny `parse_to_diagram` path (4 shapes, `-->`/`---`, `|label|`). Outside that subset it behaves in two bad ways:

1. `mermaid_lexer::tokenize_mermaid` `unwrap_or_else(panic!)`s, so `A -.-> B`, `A -- text --> B`, `classDef x fill:#f00`, `A([x])`-style multi-bracket shapes and similar abort the *caller* with `Mermaid tokenization failed: LexerError at L:C`. It does not return `ParseError`.
2. Some unsupported statements are not rejected at all: `subgraph S1 [Group]` / `end` come back as ordinary nodes named `subgraph` and `end`, and stadium `A([x])` becomes a rounded node labelled `[x]`. The result looks valid and is wrong.

**What to do.** Any consumer of the parser must wrap it in `catch_unwind` and turn a panic into a structured diagnostic (the panic text carries `L:C`), and must not treat `Ok(_)` as proof the syntax was understood. The MD04 bridge (`code/packages/rust/mermaid-diagram-ir-json`) does both and refuses reserved flowchart ids, but silent misreads such as stadium shapes remain a parser bug (DG04). The state parser (`parse_state_diagram`) returns real `ParseError`s and handles composite states. Do not read bridge golden tests as flowchart syntax coverage.

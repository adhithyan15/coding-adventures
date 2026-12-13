# mermaid-diagram-ir-json

The MD04 bridge from our Rust Mermaid parser to the TypeScript Diagram IR.
Mermaid `flowchart`/`graph` and `stateDiagram` source goes in; one versioned
JSON document comes out, shaped like the TypeScript `GraphDiagram` that
`diagram-layout-graph` consumes.

```text
Mermaid text -> mermaid-parser -> diagram-ir (Rust) -> [this crate] -> JSON
                                                         -> TS diagram-ir -> layout -> paint -> SVG
```

Spec: [`code/specs/MD04-mermaid-diagram-ir-bridge.md`](../../../specs/MD04-mermaid-diagram-ir-bridge.md).
Context: [MD03](../../../specs/MD03-static-responsive-diagrams.md), issue #21036.

## Properties

- **Pure.** `&str` in, `String` out. No files, clock, environment, processes or
  streams (`required_capabilities.json` is empty). Use the
  `mermaid-to-diagram-ir` program for I/O.
- **Never partial.** The result is one complete envelope with `status` of `ok`,
  `unsupported` or `error`. Bounds (input bytes, nodes, edges, groups, label
  characters, id bytes, nesting depth, output bytes) produce a structured error
  rather than truncated output.
- **Deterministic.** Same bytes in, same bytes out; no timestamps, no maps.
- **Labels are data.** `<`, `>`, `&`, C1 controls and bidi controls are
  `\uXXXX`-escaped; text is never interpreted. Style values are allow-listed.
- **Honest about the parser.** Parser panics become `parser_rejected` with a
  span; flowchart statements the parser would silently misread (`subgraph`,
  `end`, ...) become `unsupported_syntax`.

## Usage

```rust
use mermaid_diagram_ir_json::{convert, Bounds, Status};

let out = convert("flowchart LR\n  A[Start] --> B{Done?}\n", &Bounds::default());
assert_eq!(out.status, Status::Ok);
println!("{}", out.json); // one line of JSON ending in a newline
```

`Bounds` is injected, so a caller can tighten (or, deliberately, loosen) limits.

## Tests

Goldens live in `tests/golden/*.mmd` with their `*.json` output. Regenerate after
an intentional change with `mermaid-to-diagram-ir --pretty FILE` and review the
diff. `ts-check/verify-golden.mjs` checks every golden against the TypeScript
`GraphDiagram` shape (run manually with `node`).

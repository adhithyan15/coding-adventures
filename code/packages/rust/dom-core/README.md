# dom-core

Small DOM tree model for Venture browser packages.

This crate preserves browser-facing structure: document type nodes, elements,
attributes, text, comments, and processing instructions. Higher layers can
project this tree into `document-ast` for document rendering or combine it with
CSS/layout packages for browser rendering.

## Where it sits

```text
html-lexer ──tokens──▶ html-tree-builder / html-parser ──▶ dom_core::Document ──▶ layout, paint, Venture
```

`dom-core` is the output type of both HTML tree builders. It has no
dependencies and needs no capabilities (`required_capabilities.json` declares
none). Spec [BR04](../../../specs/BR04-repo-owned-dom.md) grows it, one bounded
brick at a time, into the DOM the repository owns.

## Usage

```rust
use dom_core::{Attribute, Document, Node};

let mut paragraph = Node::element(
    "p",
    vec![Attribute { name: "class".into(), value: "intro".into() }],
);
paragraph.children_mut().unwrap().push(Node::text("hello"));

let mut document = Document::new();
document.push_child(paragraph);

let copy = document.clone();
assert_eq!(copy, document);
```

## What it guarantees

- **Strings are stored verbatim.** It does not validate names or escape text.
  Validation belongs to the tokenizer and escaping to a serializer.
- **`Element::attribute` returns the first exact match.** Comparison is
  case-sensitive; a duplicated name returns its first value.
- **No operation recurses on depth.** `Drop`, `Clone` and `==` on an `Element`
  use heap stacks, so a tree of any depth is dropped, copied and compared with
  constant native stack. `{:?}` writes the derived format, also from a heap
  stack, to `MAX_DEBUG_DEPTH` (128) levels and then an elision marker. Before this, a 200,000-level chain
  aborted the process with a stack overflow (CWE-674, issue #22451).
- Because `Element` implements `Drop`, move a field out of an owned `Element`
  with `std::mem::take(&mut element.children)`, not by destructuring.

## Checks

`BUILD` runs the tests and the repository's capability analyzer. The crate also
has `#![forbid(unsafe_code)]`, denies the lossy `as`-cast lints (enforced when
Clippy runs), and keeps `build = false` with no dependencies.

## Tests

```bash
cargo test -p dom-core
```

- `tests/api_test.rs` checks each claim in this README and the doc comments,
  with negative controls for equality.
- `tests/deep_tree_test.rs` is the hostile-shape corpus (CWE-674, 400, 770,
  1050): 200,000-level chains on a 256 KiB thread, wide trees and large
  strings.
- `tests/debug_mirror_test.rs` compares `{:?}` with a derived mirror.
- `tests/scaling_test.rs` checks that cost grows linearly with depth and width.
- `tests/manifest_test.rs` keeps build scripts, proc-macros and dependencies
  out of `Cargo.toml`.

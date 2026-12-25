# warrant-layout-v1

Shared fixtures for Warrant **source admission** (VER04a) and **significant
layout** (VER04b). Two independent readers must agree on them, as
[VER04z](../../VER04z-warrant-go-front-end.md) §4 describes:

- `rust/warrant-grammar`, the reference reader. The program
  `code/programs/rust/warrant-layout-dump` runs it to produce
  `expected.json`; and
- `go/warrant-syntax`, the independent Go reader, whose conformance test
  compares itself against `expected.json`.

## Layout

- `inputs/`: frozen source files, named `*.wsrc`. They are not real Warrant
  documents, and many are deliberately broken, so they do not use the
  `.warrant` extension that tools treat as a document.
  - `spec-*` and `profile-*` are copies of real Warrant documents.
  - `syntax-*` are the sources of the `warrant-syntax-v1` cases.
  - `edge-*` are hand-written boundary cases: CRLF, a bare CR, a BOM, NUL,
    invalid UTF-8, tabs, bad dedents, indentation exactly at and just past
    the depth limit, brackets across lines, literals, and comments.

  These are copies, not links. Editing a real spec does not change them.
  `.gitattributes` marks them `binary`, so git never rewrites their line
  endings.
- `expected.json`: one line per input. Each line gives either the error
  (stage, kind, original byte range) or the tokens. Each token is written as
  `[kind, text, start, end, ostart, oline, ocol, oend, oendline, oendcol]`.

## Regenerating

From `code/programs/rust/warrant-layout-dump`:

```sh
cargo run --release              # rewrite expected.json
cargo run --release -- --check   # verify it
```

Regenerate only on purpose: when an input is added, or when Rust's behaviour
changes after a reviewed decision. Then make the Go reader agree.

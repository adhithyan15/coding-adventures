# warrant-syntax (Go)

An independent Go reader for [Warrant](../../../specs/VER04-warrant-language.md),
the repository's specification language. This is slice **G1** of
[VER04z](../../../specs/VER04z-warrant-go-front-end.md):

- **source admission** (VER04a) and
- **significant-layout capture** (VER04b).

## Why it exists

Until now, only the Rust crate `rust/warrant-grammar` read `.warrant` files
completely, so a bug in it had nothing to disagree with. This package is a
second reader. It is written from the specifications and checked against Rust
on shared, frozen fixtures. Later slices add the parser, the checker, port
declarations and a Go interface generator (VER04z §2). The aim is that
Kiln's host-service interfaces can be declared in Warrant and generated.

## Where it sits

```
bytes ──Admit──▶ SourceDocument ──CaptureLayout──▶ []LayoutToken ──▶ (G2: parser)
```

## Usage

```go
import ws "github.com/adhithyan15/coding-adventures/code/packages/go/warrant-syntax"

doc, err := ws.Admit(src, ws.DefaultSourceLimits())
if err != nil {
    return err // *ws.SourceError: a kind and maybe a byte range, never source text
}
tokens, err := ws.CaptureLayout(doc, ws.DefaultLayoutLimits())
if err != nil {
    return err // *ws.LayoutError
}
for _, t := range tokens {
    span, _ := t.OriginalSpan(doc) // original byte offset, line and column
    fmt.Println(t.Kind, t.Text, span.Start.Line, span.Start.ByteColumn)
}
```

## Guarantees

- **Bounded.**
  - Source is at most 1 MiB.
  - Token count, indentation depth and scan work all have limits.
  - A caller may tighten a limit, never raise one past its ceiling.
- **Closed errors.** Every refusal is one of a fixed set of kinds, with code
  `W0001` and an optional original byte range. No error message contains
  source text.
- **No authority.** The package reads only the bytes it is handed. Its
  `required_capabilities.json` declares nothing.
- **Same answers as Rust.** `conformance_test.go` compares every token and
  error on the 120 `warrant-layout-v1` fixtures with what `rust/warrant-grammar`
  produced. The fixtures include planted-bug boundaries: each of several
  mutations of this package was confirmed to fail the comparison.
- **Fuzzed.** `FuzzAdmitAndCapture` checks invariants on arbitrary bytes:
  - admission accepts exactly the admissible inputs;
  - tokens are in order, inside the text, and map back to the original;
  - synthetic tokens have no width;
  - indentation balances.

## Testing

```sh
go test -count=1 ./... -cover          # unit, conformance, fuzz seeds (~95% coverage)
go test -race -count=1 ./...
go test -run='^$' -fuzz=FuzzAdmitAndCapture -fuzztime=60s .
```

If Rust's behaviour changes on purpose, regenerate the expected answers from
`code/packages/rust/warrant-grammar`:

```sh
cargo run -p coding_adventures_warrant_grammar --example dump_layout
```

Review the diff, then make this package agree.

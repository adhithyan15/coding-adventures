# VER04z — an independent Warrant front end in Go

**Status:** Draft. Slice G1 is implemented with this spec; G2 to G6 are
planned.
**Parent:** [VER04](VER04-warrant-language.md) §2.
**Builds on:** [VER04a](VER04a-warrant-source-admission.md) (source
admission) and [VER04b](VER04b-warrant-layout-capture.md) (layout capture).
**Serves:** [KILN18](KILN18-hermetic-verified-roadmap.md) §3, where Kiln's
ports become interfaces generated from declarations.

## 1. Why a second front end, and why Go

Today only one program reads `.warrant` files completely: the Rust crate
`rust/warrant-grammar`. The Python oracle (`python/warrant-oracle`) is a
second, independent reading, but only of the corpus subset. Nothing written
in Go reads Warrant at all. The Go packages that carry a `.warrant` file
implement it by hand, and they receive evidence only through the corpus
that Rust produces.

The owner's direction (2026-12-17):

1. **Warrant becomes the language interfaces are generated from.** A port
   is declared once in Warrant, with its operations, bounds, errors and
   claims. The Go interface, its scoped wrappers and its property and fuzz
   tests are generated from that declaration. `required_capabilities.json`
   stays as the grant manifest, and a check makes the two agree.
2. **Go gets its own, independent front end.** It is written from the
   specs and checked against Rust on shared fixtures, not translated
   from Rust's output. Two independent readings that agree are stronger
   evidence than one. A Go program such as Kiln can then read Warrant with
   no Rust toolchain.

The front end is built in small slices. Each slice must agree with Rust
exactly before the next one starts.

## 2. Slices

| Slice | Scope | Done when |
|---|---|---|
| **G1 · source and layout** | Source admission (VER04a) and significant-layout capture (VER04b), in `go/warrant-syntax` | The Go and Rust outputs are equal on every `warrant-layout-v1` case (§4), and fuzzing finds no panic or limit overrun |
| **G2 · parser** | The guarded parser, producing an AST | Go accepts and refuses the same `warrant-syntax-v1` cases as Rust, with the same witnesses. A canonical AST dump agrees on the shared fixtures |
| **G3 · checker** | The pure-profile checker: names, types, bounds | The same diagnostics code as Rust on a checker fixture set |
| **G4 · port declarations** | A Warrant construct for an interface: operations, errors, bounds, and the capability each operation needs. It extends VER04n's opaque types and is added to both front ends | Both front ends accept and refuse the same port fixtures |
| **G5 · Go interface emitter** | Generates the Go interface, the scoped wrappers and the property and fuzz test skeletons from a port. It also cross-checks the port against `required_capabilities.json` | The generated code for a fixture port is byte-stable. A port that disagrees with its manifest fails |
| **G6 · first real port** | KILN18's `SourceControl` port, declared in Warrant and generated | The Go build tool's change detection runs through the generated interface |

## 3. G1 contract

`go/warrant-syntax` provides:

```go
func Admit(src []byte, limits SourceLimits) (*SourceDocument, error)
func CaptureLayout(doc *SourceDocument, limits LayoutLimits) ([]LayoutToken, error)
```

These follow VER04a and VER04b exactly. In particular:

- **Admission.** The order of checks:
  1. the limits themselves;
  2. the size;
  3. the scan work;
  4. UTF-8;
  5. a leading BOM;
  6. NUL bytes; and
  7. a CR that is not followed by LF.

  Each CRLF becomes LF; every other byte is kept. Positions map back to
  the original bytes through one table of line starts.
- **Layout.**
  - `INDENT`, `DEDENT` and `NEWLINE` are synthetic tokens. Each sits at a
    zero-width position.
  - Real tokens are words, symbols, numbers, bytes literals and text
    literals, each with a half-open span.
  - Indentation is ignored inside brackets.
  - A tab in indentation is an error.
  - A dedent to a level never opened is an error.
- **Limits.** The default limits and the ceilings are the same as Rust's.
  A caller can tighten a limit but never raise one past its ceiling.
- **Errors** are a closed set of kinds, each with the stable code `W0001`
  and an optional byte range. No error carries source text.
- **No authority.** The package declares no capabilities. It uses only
  `errors`, `fmt`, `sort` and `unicode/utf8` from Go's standard library.

## 4. The `warrant-layout-v1` fixtures

Fixtures live in `code/specs/fixtures/warrant-layout-v1/`:

- `inputs/`: frozen source files, named `*.wsrc` so that no tool mistakes
  them for real Warrant documents (many are deliberately broken). Some are
  copies of real `.warrant` specs from the repository. The rest are hand-written edge cases: CRLF, a bare
  CR, a BOM, NUL, invalid UTF-8, tabs, a bad dedent, brackets across
  lines, literals with suffixes, unterminated strings, and non-ASCII
  symbols.

  The inputs are copies, not links. Editing a real spec therefore never
  changes these fixtures, and never re-runs either front end's tests.
- `expected.json`: Rust's answer for every input. It is produced by the
  program `code/programs/rust/warrant-layout-dump`, which depends on
  `rust/warrant-grammar`. Its build runs with `--check`, so a change in
  Rust's behaviour fails it until the expected answers are regenerated and
  reviewed. It is a separate program, not an example inside the crate, so
  adding or changing it never re-tests the crate's many dependents.

For each input, `expected.json` records:

- the input's file name and its SHA-256;
- either the error, as its stage (`source` or `layout`), its kind, and its
  byte range or null;
- or the tokens. Each token is written as
  `[kind, text, start, end, ostart, oline, ocol, oend, oendline, oendcol]`:
  - the normalized span, as `start` and `end`;
  - the original span, as a byte offset, line and column for each end.

  Synthetic tokens have empty text and zero width.

The Go tests read `expected.json` and the inputs, and compare every field.

## 5. Non-claims

- G1 parses nothing. Acceptance of a whole document starts at G2.
- Agreement on fixtures is evidence of equivalence, not proof. Fuzzing
  widens the evidence; it does not complete it.
- Rust stays the canonical front end until the owner decides otherwise.
  When the two disagree, it is a finding to resolve in the specs, not a
  vote.

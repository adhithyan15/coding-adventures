# Changelog

## [0.1.0] - 2026-12-21

### Security

- `RenderEvent` writes a field whose key repeats one of its own names
  (`problem`, `index`, `cause`, `invalid-key`) as `invalid-key`, so a
  field cannot plant a second `problem=` that a last-key-wins log reader
  would believe. `TestRenderEvent` and `FuzzRenderEvent` check it.
- A nil `*Error[P]` held as an error no longer panics: `Error()` returns
  `unknown` and `Unwrap` returns nil, so `errors.Is` and `errors.As`
  stop there.
- `TestNoFmtInDependencyClosure` fails, rather than skips, when the go
  command is missing: a check that cannot run has not passed.

### Added

- The shared diagnostics shape of KILN20 (issue #21842, slice 3).
  - `Problem`, the constraint a package's own closed enum satisfies
    (`~uint8 | ~uint16`, `String`, `Error`), so the generic helpers are
    instantiated per package and two packages' problems never match.
  - `Error[P]` with `Problem`, `Index`, `Fields` and a cause `Err`.
    `Error()` is the catalog sentence only; `Unwrap` returns the problem
    and the cause, so `errors.Is` and `errors.As` see through it as they
    did through `fmt.Errorf`'s `%w`. `Fail`, `FailAt` and `Wrap` copy
    their fields and return `error`.
  - `Recorder[E]`, `Discard[E]`, `Event[P]`, `EventOf` (copies the
    fields) and `RenderEvent`, which writes one `key=value` line with
    quoted field values, `invalid-key` for a non-token key, and
    `cause=yes` in place of the cause's text.
  - `Code`, `CodesValid`, `IsToken`, `Messages[P]` and
    `MessagesComplete` for the `tokens.go` / `messages.go` split.
- `simulated.Recorder[E]`, a goroutine-safe collecting test double.
- `guard`: `ShippedFiles`, `ImportsOutside`, `InlineSentences` and
  `IsSentence`, the KILN19 §5 guard tests written once over an `fs.FS`.
  A file that cannot be listed, read or parsed is an error, never a
  pass. The guard follows the shape itself (its own `Problem`,
  `tokens.go` and `messages.go`).
- Tests: an import allowlist per package (`errors` and `strconv` only
  for the root), no inline sentences, a `go list -deps` check that `fmt`
  is not in the shipped packages' import closure, negative controls for
  each guard on in-memory trees, and `FuzzRenderEvent`, which reads every
  rendered line back into exactly the field it came from.

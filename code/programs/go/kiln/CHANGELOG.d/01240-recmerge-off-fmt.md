# recmerge: off fmt, with its void causes byte-for-byte unchanged

`internal/recmerge` no longer uses `fmt` (KILN18 §3.5.1, issue #21842), and
its entry leaves `fmtBaseline`. After #22316 (policyfix) the baseline drops
from 1,494 references in 16 directories to 1,488 in 15. (The testdata-tools
slice, #22317, also removes 6 references and 2 directories; whichever of the
two lands second takes the baseline to 1,482 in 13.)

Its six uses all built void causes: `void` and `voidStrict` took a format
for `fmt.Sprintf`, and four `bad(fmt.Sprintf(...))` calls built a binding
cause's detail. A void cause is what `kiln record-merge` prints under
"run VOID", but it is also part of the verdict: `Result.RunVoid` is sorted by
its bytes and capped at `MaxCauses`, `RunVoidCount` counts distinct bytes,
and the sandbox record tests find causes by their text. So the causes are
treated as recorded output and keep every byte.

- `messages.go` holds every word of every void cause as a constant, and the
  `why` texts of an M1 cause. `causes.go` has one builder per cause, joining
  them with `strconv.Itoa` (was `%d`), `strconv.Quote` (was `%q`), the string
  itself (`%s`) and `err.Error()` (`%v`). `void` and `voidStrict` take the
  finished cause.
- `tokens.go` holds the worded reasons `emit` adds (`manifest-invalid:...`,
  `manifest-too-large`), unchanged.
- `TestCauseBytesMatchFmt` compares every builder with `fmt.Sprintf` of the
  old format string over every combination of awkward values: zero, plus and
  minus one, the `int` and `int32` extremes; empty, quoted, control-character,
  invalid UTF-8, non-ASCII and verb-like strings; empty, verb-like and
  wrapped errors (58 cases, about 23,000 comparisons). `TestCauseBytesGolden`
  pins some causes as literal bytes, and `TestManifestReasonBytes` pins the
  reason tokens. Running main's recmerge tests against the old and the new
  `merge.go`, with every cause dumped, gave the same 4,832 causes.
- `guards_test.go` adds the KILN19 §5 guards through `go/diagnostics/guard`:
  an import allowlist without `fmt`, and no sentence outside `messages.go`
  and `tokens.go`.
- No `diagnostics.Problem` was added: `Merge` returns a `Result`, not an
  error, so recmerge has no error text to move onto a catalog.
- One behaviour differs, only for a broken error: `fmt` recovered a panic
  in an error's `Error` method and printed a `%!v(PANIC=...)` marker; the
  merge now lets it panic. The errors it formats come from `recfmt`'s
  validators, `recfmt.PartitionDigest` and the injected `Keys`, none of which
  panics.

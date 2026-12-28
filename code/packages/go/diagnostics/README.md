# diagnostics

One shape for saying what went wrong, shared by every Kiln and build-tool Go
package ([KILN20](../../../specs/KILN20-shared-diagnostics.md), issue #21842).
It does three things without `fmt`:

1. **Errors are values.** Each package owns a closed `Problem` enum. An
   `*Error[P]` carries the problem, a position, outside data as `Fields`,
   and the error that caused it. `Error()` is the catalog's sentence for
   the problem and *nothing else*, so nobody can come to depend on a path
   or a cause's text in it (Hyrum's law).
2. **Diagnostics go to an injected `Recorder`.** The composer picks it (a
   log, a store, a test double, `Discard`); a library never does.
3. **Every string has one home.** Machine tokens in `tokens.go` (never
   translated), human sentences in `messages.go` (one catalog, so they can
   be reworded or translated, into French for example).

The package imports only `errors` and `strconv`, neither of which imports
`fmt`, so it works on hosts that have no `fmt` (WebAssembly, small
runtimes). It reads no file, clock, stream or environment.

## Where it fits

```
Kiln / build-tool package  --- returns --->  *diagnostics.Error[pkg.Problem]
        |                                         | Unwrap: pkg.Problem, cause
        | Record(event)                           |
        v                                         v
diagnostics.Recorder[E]  <--- injected by --- main / test (the composer)
```

It generalizes what `go/source-control` and `go/source-control-git` wrote by
hand (KILN19 §5), and adds the piece most of Kiln needs: wrapping a cause the
way `fmt.Errorf("...: %w", err)` did, without pasting it into the text.

## Usage

A package declares its problems once:

```go
// diagnostics.go
type Problem uint8

const (
	ProblemNone Problem = iota
	ProblemReadFailed
	problemEnd // one past the last; keep last
)

func (p Problem) String() string { return diagnostics.Code(p, problemCodes[:]) }
func (p Problem) Error() string  { return English().Problem(p) }

type Error = diagnostics.Error[Problem]
type Messages = diagnostics.Messages[Problem]

// tokens.go
const keyPath = "path"

var problemCodes = [problemEnd]string{
	ProblemNone:       "none",
	ProblemReadFailed: "read-failed",
}

// messages.go
func English() Messages {
	return Messages{
		Prefix: "mypkg: ",
		Problems: []string{
			ProblemNone:       "no problem",
			ProblemReadFailed: "the input file could not be read",
		},
	}
}
```

and replaces each `fmt.Errorf`:

```go
// before
return fmt.Errorf("read %s: %w", path, err)
// after
return diagnostics.Wrap(ProblemReadFailed, err, diagnostics.Field{Key: keyPath, Value: path})
```

Callers branch on values, never on text:

```go
errors.Is(err, mypkg.ProblemReadFailed) // the problem
errors.Is(err, fs.ErrNotExist)          // the cause, as %w kept it
var e *mypkg.Error
errors.As(err, &e)                      // e.Fields, e.Index, e.Err
```

A composer that wants a log line records the error as an event:

```go
if ev, ok := diagnostics.EventOf[mypkg.Problem](err); ok {
	rec.Record(ev) // rec is a diagnostics.Recorder[diagnostics.Event[mypkg.Problem]]
	line := diagnostics.RenderEvent(ev)
	// problem=read-failed path="/tmp/a b" cause=yes
}
```

A package's tests check its catalog and codes, and run the two guards:

```go
diagnostics.MessagesComplete(English(), problemEnd)
diagnostics.CodesValid(problemCodes[:], problemEnd)

fsys := os.DirFS(".")
files, _ := guard.ShippedFiles(fsys)
bad, _ := guard.ImportsOutside(fsys, files, []string{"errors", "strconv", ...}) // no "fmt"
lits, _ := guard.InlineSentences(fsys, files) // none outside messages.go, tokens.go
```

A program that still uses `fmt` in many places holds it with the KILN18
§3.5.1 ratchet instead, until its packages reach zero. Kiln and the build
tool both run it:

```go
c, err := guard.CountImportRefs(os.DirFS("."), "fmt", "fmt") // whole tree, testdata too
// check c.Seen against a floor and landmark files, then:
for _, d := range guard.CompareBaseline(c.Refs, fmtBaseline) {
	// d.Kind: DriftAbove (a new use), DriftBelow (lower the entry),
	// DriftBadEntry (a zero or negative entry)
}
```

The walk refuses any symlink, a dot import of the counted package and any
`//go:linkname`, and fails on a directory it cannot list or a file it
cannot read or parse. It counts direct references only: a wrapper exported
by a file that already uses `fmt` is not counted.

## Packages

| Package | What | Ships? |
|---|---|---|
| `diagnostics` | `Problem`, `Error[P]`, `Fail`, `FailAt`, `Wrap`, `Field`, `Event[P]`, `EventOf`, `RenderEvent`, `Recorder[E]`, `Discard[E]`, `Messages[P]`, `MessagesComplete`, `Code`, `CodesValid`, `IsToken` | yes |
| `diagnostics/simulated` | `Recorder[E]`, a collecting test double | tests only |
| `diagnostics/guard` | `ShippedFiles`, `ImportsOutside`, `InlineSentences`, `IsSentence`, and the reference ratchet `CountImportRefs` / `CompareBaseline`, all over an `fs.FS` | tests only |

## Testing

```sh
go vet ./...
go test -count=1 -coverpkg=./... -cover ./...
go test -race -count=1 ./...
go test -run='^$' -fuzz=FuzzRenderEvent -fuzztime=60000x -parallel=1 .
```

The module's own tests hold it to its rule: an import allowlist per
package (`errors` and `strconv` for the root, no `fmt`), no inline
sentences, and a `go list -deps` check that `fmt` is nowhere in the shipped
packages' import closure.

## Non-claims

The guards check direct imports and literal sentences; they do not follow
wrappers, and a sentence joined from single words passes them. `Fields`
hold outside data on purpose: a composer that logs them logs outside data,
quoted. See KILN20 §7.

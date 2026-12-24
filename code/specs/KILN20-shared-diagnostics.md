# KILN20 — One diagnostics shape for every Kiln and build-tool package

**Status:** Draft, implemented with `go/diagnostics`, issue #21842 (slice 3).
**Parent:** KILN19 §5 (the shape `go/source-control` and
`go/source-control-git` hand-roll), and the `fmt` rule planned as
KILN18 §3.5.1 (PR #22270).
**Consumers:** every Go package of Kiln (`code/programs/go/kiln`) and of
the build tool (`code/programs/go/build-tool`). The first is Kiln's
`internal/policyfix`.

## 1. Why a shared package

KILN19 §5 gives a package four things: errors as values (`Problem`,
`*Error`), an injected `Recorder`, stable tokens in `tokens.go`, and every
sentence in a `Messages` catalog in `messages.go`. `go/source-control`
and `go/source-control-git` each wrote that by hand, and the two copies
already differ: one `*Error` has no cause, the other has one.

Kiln and the build tool are about to adopt the same shape package by
package (issue #21842). Hand-rolling it again in each of 17 Kiln
directories, and more in the build tool, would multiply the drift. There
is also one gap neither copy fills. Of Kiln's 1,495 references to `fmt`,
1,257 are `fmt.Errorf("...: %w", cause)`. That idiom does two things at
once:

1. it keeps the cause reachable (`%w`), so `errors.Is` and `errors.As`
   still see it; and
2. it pastes the cause's text, and often a path or other outside data,
   into the new error's text.

The first is wanted. The second is what this rule removes: a caller that
can read an error's text will parse it (Hyrum's law), and a path in a
message is outside data the package has no business echoing. The shared
package keeps (1) and drops (2).

## 2. Where this rule lives, and why here

This is a new spec rather than a section of KILN18 or KILN19:

- KILN19 is the source-control port's contract. This package is used by
  every Kiln and build-tool package, most of which have nothing to do
  with source control.
- KILN18 §3.5.1 states the rule ("no `fmt`") and its ratchet. It is in
  an open pull request (#22270), and it says a shared shape is "planned
  as later work". This spec is that work. Keeping it separate means the
  two changes do not edit the same lines, and either can land first.
  Once both have landed, §3.5.1 can point here.

## 3. The package: `go/diagnostics`

Module `github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics`.
Its shipped code imports only `errors` and `strconv`. It reads no file,
clock, stream or environment, and it declares no capabilities.

### 3.1 The problem constraint

```go
type Problem interface {
	~uint8 | ~uint16
	String() string // the stable code, from the package's tokens.go
	Error() string  // the sentence, from the package's English() catalog
}
```

Each package keeps its own closed enum (`type Problem uint8`) and
satisfies this constraint. The generic functions below are instantiated
with that enum, so one package's problems cannot be mixed with another's.
`errors.Is(err, policyfix.ProblemHostRootsInvalid)` can never match a
`source-control` problem with the same number, because the two are
different types.

Because each `Problem` is itself an `error`, `errors.Is(err, ProblemX)`
is how callers branch.

### 3.2 Errors

```go
const NoIndex = -1

type Field struct{ Key, Value string }

type Error[P Problem] struct {
	Problem P
	Index   int     // a position (a line, a field, an exit code), or NoIndex
	Fields  []Field // outside data, for a caller or a Recorder to read
	Err     error   // the cause, if any
}

func (e *Error[P]) Error() string   // e.Problem.Error(), and nothing else
func (e *Error[P]) Unwrap() []error // [Problem] or [Problem, Err]

func Fail[P Problem](p P, fields ...Field) error
func FailAt[P Problem](p P, index int, fields ...Field) error
func Wrap[P Problem](p P, cause error, fields ...Field) error
```

The rule that makes this safe:

- **`Error()` is the package's sentence for the problem. Nothing else.**
  Not the index, not the fields, not the cause's text. So the text of an
  error depends only on its `Problem` and on the catalog, and a caller
  gains nothing by parsing it.
- **The cause is kept, not printed.** `Unwrap` returns both the
  `Problem` and the cause, so `errors.Is(err, fs.ErrNotExist)` and
  `errors.As(err, &pathErr)` work through a `Wrap` exactly as they did
  through `fmt.Errorf("...: %w")`.
- **Outside data is data.** A path, a name or a count goes in `Fields`,
  each a `Key` from the package's `tokens.go` and a `Value` that is never
  parsed or translated. A caller reads it with `errors.As`, or hands it to
  a `Recorder` (§3.3). It never reaches message text.

A nil `*Error[P]` is safe to hold as an error, for example as another
error's cause: its `Error()` is `unknown` and its `Unwrap` returns nil, so
`errors.Is` and `errors.As` stop there instead of panicking.

`Fail`, `FailAt` and `Wrap` copy the fields they are given, so a caller
that reuses its slice cannot change an error already returned. They
return `error`, not `*Error[P]`, so a nil `*Error` can never become a
non-nil interface.

Migrating `fmt.Errorf`:

```go
// before
return fmt.Errorf("read %s: %w", path, err)
// after
return diagnostics.Wrap(ProblemReadFailed, err, diagnostics.Field{Key: keyPath, Value: path})
```

### 3.3 Recorders and events

```go
type Recorder[E any] interface{ Record(E) }
type Discard[E any] struct{}

type Event[P Problem] struct {
	Problem P
	Index   int
	Fields  []Field
	Err     error
}

func EventOf[P Problem](err error) (Event[P], bool)
func RenderEvent[P Problem](e Event[P]) string
```

- A package that reports what it did takes a `Recorder[E]` as an explicit
  parameter, with `E` its own event type, or the ready-made `Event[P]`.
  The composer injects it at the application boundary: a log collector, a
  structured store, a counter, a test double, or `Discard`. There is no
  global recorder and no default (CLAUDE.md 16).
- `EventOf` finds the package's `*Error[P]` in an error chain and turns it
  into an `Event[P]`. A composer can record any error it receives this
  way without knowing which package made it.
- `RenderEvent` writes one line using only `strconv`, for composers that
  want text and have no formatter:

  ```
  problem=read-failed index=3 path="/tmp/a b" cause=yes
  ```

  The index appears only when it is not `NoIndex`. Field values are
  quoted with `strconv.Quote`, so a value holding a newline or
  `problem=` cannot forge a second record. A key that is not a token
  (§3.4) is written as `invalid-key`. So is a key that repeats one of
  `RenderEvent`'s own names (`problem`, `index`, `cause`, `invalid-key`):
  otherwise `Field{Key: "problem", Value: "none"}` would put a second
  `problem=` on the line, and a reader that keeps the last value of a key
  would read the wrong problem, index or cause. So each of those names
  appears at most once per line. The cause's text is never written,
  only `cause=yes`: a composer that wants it reads `Err` itself.

The test double is `diagnostics/simulated.Recorder[E]`, which keeps every
event and returns copies (`Events()`), as `source-control/simulated` does.
It is in its own package so that it is never linked into a shipped binary.

### 3.4 Tokens and the catalog

```go
const UnknownCode = "unknown"

func Code[P Problem](p P, codes []string) string
func CodesValid[P Problem](codes []string, end P) bool
func IsToken(s string) bool

type Messages[P Problem] struct {
	Prefix   string
	Problems []string // indexed by P
}

func (m Messages[P]) Problem(p P) string
func MessagesComplete[P Problem](m Messages[P], end P) bool
```

- `Code` is the body of a package's `Problem.String()`: its code from
  `tokens.go`, or `unknown` outside the range.
- A token is non-empty lowercase ASCII letters, digits and single inner
  hyphens (`read-failed`). `CodesValid` reports whether a code table has
  exactly one token per problem from 0 up to `end`, with no repeats.
- `Messages.Problem` is the body of a package's `Problem.Error()`: the
  prefix and the sentence, or the prefix and `unknown` when there is no
  sentence.
- `MessagesComplete` reports whether a catalog has exactly one non-empty
  sentence per problem from 0 up to `end`. A package's tests call it on
  `English()`. A composer can call it on any translation it loads.

### 3.5 Guards: `diagnostics/guard`

```go
func ShippedFiles(fsys fs.FS, dirs ...string) ([]string, error)
func ImportsOutside(fsys fs.FS, files, allowed []string) ([]Import, error)
func InlineSentences(fsys fs.FS, files []string) ([]Literal, error)
func IsSentence(s string) bool
```

These are KILN19 §5's two guard tests, written once. They take an
`fs.FS`, so the test that calls them grants the files (`os.DirFS(".")`);
the guard package itself never opens a path.

- `ShippedFiles` lists the non-test `.go` files directly in each
  directory, sorted.
- `ImportsOutside` returns every import not on the allowlist. Files are
  parsed without build tags, so every platform's files are checked on
  every host.
- `InlineSentences` returns every string literal that looks like a
  sentence (a letter, one or more spaces, a letter) outside
  `messages.go` and `tokens.go`.
- A file that cannot be read or parsed is an error, never a pass. The
  calling test also checks that it saw at least the files it expects, so
  a walk that sees nothing cannot pass.

The guard package also holds the KILN18 §3.5.1 reference ratchet, which
a whole program runs while its packages are still moving off `fmt`:

```go
func CountImportRefs(fsys fs.FS, importPath, pkgName string) (RefCount, error)
func CompareBaseline(counts, baseline map[string]int) []Drift
```

- `CountImportRefs` walks the whole tree, `testdata` included, and counts
  per directory the references that non-test `.go` files make to
  `importPath`, exactly as KILN18 §3.5.1 items 1, 6 and 7 describe. It
  returns the counts and every file it saw. `pkgName` is the name an
  import without a rename is known by. The caller states it, because a
  guess from the path (`math/rand/v2` is `rand`) could undercount.
- It refuses any symlink (`ProblemSymlink`), any other entry that is
  neither a regular file nor a directory, such as a Windows junction
  (`ProblemIrregular`), a dot import of the counted package
  (`ProblemDotImport`) and any `//go:linkname` (`ProblemLinkname`).
  Refusing irregular entries is stricter than Kiln's first copy, which
  refused symlinks only: Go reports a junction as irregular, and the walk
  could skip one. A directory it cannot list is `ProblemUnlistable`.
  On any error it returns no counts.
- `CompareBaseline` returns each disagreement, sorted by directory:
  `DriftAbove` for a count above its entry or a directory with no entry,
  `DriftBelow` for a count below its entry, and `DriftBadEntry` for an
  entry that is zero or negative. So the counts must equal the baseline.
- The program keeps its own baseline, floor, landmark files and failure
  messages (KILN18 §3.5.1 items 2 to 5). Kiln and the build tool both
  call this one counter, so they cannot drift apart. It was Kiln's
  `fmt_ratchet_test.go` until the build tool needed it.

The guard package follows this spec itself: its errors are
`*diagnostics.Error[guard.Problem]` with its own `tokens.go` and
`messages.go`.

## 4. How a package adopts it

1. **`diagnostics.go`** declares the closed enum and wires it:

   ```go
   type Problem uint8

   const (
   	ProblemNone Problem = iota
   	ProblemReadFailed
   	problemEnd // one past the last; keep last
   )

   func (p Problem) String() string { return diagnostics.Code(p, problemCodes[:]) }
   func (p Problem) Error() string  { return English().Problem(p) }

   type Error = diagnostics.Error[Problem]
   ```

2. **`tokens.go`** holds `problemCodes` (`[problemEnd]string`, so a code
   table longer than the enum does not compile), field keys, file names
   and every other string a machine reads.
3. **`messages.go`** holds `English()`, returning a fresh
   `diagnostics.Messages[Problem]` built from a slice literal each call,
   so a composer can copy and edit it without changing the English one.
   A translation is the same shape:

   ```go
   func French() Messages {
   	m := English()
   	m.Problems[ProblemReadFailed] = "le fichier n'a pas pu être lu"
   	return m
   }
   ```

4. **Recorder injection.** A function that reports events takes a
   `diagnostics.Recorder[E]` as a parameter. Only the composer (`main`,
   or a test) picks the implementation.
5. **Tests**:
   - `MessagesComplete(English(), problemEnd)` and
     `CodesValid(problemCodes[:], problemEnd)`;
   - an import allowlist through `guard.ImportsOutside`, without `fmt`;
   - no inline sentences through `guard.InlineSentences`;
   - and, for each `fmt.Errorf` replaced, a test that the cause is still
     reachable with `errors.Is` or `errors.As`, and that the outside data
     is not in `Error()`.
6. **The ratchet.** When a directory of Kiln reaches zero uses of `fmt`,
   its line is removed from the KILN18 §3.5.1 baseline in the same
   change.

A package that already has its own shape, like `go/source-control`, can
keep it. Moving it onto this package is a separate, optional change.

## 5. Behaviour that changes when a package migrates

- Error text no longer contains outside data or the cause's text. A
  test or a caller that matched on that text must use `errors.Is` on the
  problem, or `errors.As` on the cause or on `*Error[P]`, instead.
- A `panic` with an error value prints `Error()`, so a panic no longer
  shows the cause's text. The cause stays reachable to code that
  recovers the value.

## 6. Generating it from Warrant ports (VER04z G4, G5)

VER04z G4 adds a Warrant `port` declaration: operations, errors, bounds
and the capability each operation needs. G5 emits the Go interface from
it. This package is the runtime that emitted code targets, so the
emitter stays small:

| Port declaration | Emitted Go |
|---|---|
| the port's error set | `type Problem uint8`, its constants, `problemEnd`, and the `String`/`Error` methods of §4 step 1 |
| each error's name | its entry in `problemCodes` (tokens.go), checked by `CodesValid` |
| each error's description | its English sentence (messages.go), checked by `MessagesComplete` |
| an error's typed payload (a path, a count) | `Field` keys in tokens.go, and the `Fail`/`Wrap` call that carries them |
| the port's events | an event type `E`, and a `Recorder[E]` parameter on each operation that reports |

A generated package then has no hand-written diagnostics code. Only the
English sentences are written by people, and a translation is another
catalog. Until G4 and G5 exist, packages write these by hand in the shape
of §4, and the emitter's byte-stable output (VER04z G5) can later be
compared against them.

## 7. Non-claims

- This package does not take `fmt` out of any binary. `errors` and
  `strconv` do not import it, but a program's other dependencies may.
- The guards check direct imports and literal sentences. They do not
  follow a wrapper that another package exports, and a sentence built by
  concatenating words passes them.
- `Fields` values are outside data. A composer that writes them to a log
  writes outside data to its log; `RenderEvent` quotes them, and that is
  all it does.
- `Error[P]` is not a sandbox: a package can still put outside data into
  `Fields`, and a composer can still print a cause's text. The rule keeps
  that text out of the package's own messages.

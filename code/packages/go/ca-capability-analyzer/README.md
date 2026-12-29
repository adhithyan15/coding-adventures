# ca-capability-analyzer

A Go static analysis tool that enforces capability manifest discipline across the monorepo.

## What It Does

Every Go package in this repository declares its OS-level capabilities in a `required_capabilities.json` file. The `capability-cage-generator` bakes those declarations into `gen_capabilities.go`, providing the Operations system (`op.File.ReadFile`, `op.Time.Now`, etc.) as the only sanctioned way to access OS resources.

`ca-capability-analyzer` closes the gap: it walks the AST of every `.go` file in a package and reports any raw stdlib calls that bypass the Operations system.

Manifest loading also validates category and action as a closed pair using the
36-pair Spec 13 taxonomy. Unknown vocabulary, invalid cross-pairs and device
or `web-storage:` targets outside their grammar fail before the analyzer can
synthesize a wildcard declaration.

```
Package source files
       │
       ▼
  ca-capability-analyzer
       │
       ├── Detects raw OS calls → os.ReadFile, time.Now, net.Dial, ...
       │
       ├── Detects banned constructs → unsafe.Pointer, import "C", plugin.Open, ...
       │
       └── Compares against required_capabilities.json
              │
              ├── Detected ⊆ Declared → EXIT 0 (pass)
              └── Detected ⊄ Declared → EXIT 1 (violations)
```

## Where It Fits

This package implements Layers 3 and 4 of the capability security system described in [spec 13](../../../specs/13-capability-security.md) and [D21](../../../specs/D21-capability-cage.md):

| Layer | Role | Tool |
|-------|------|------|
| 3 | Linter (developer feedback) | Run in `BUILD` alongside tests |
| 4 | CI Gate (independent check) | Run in `capability-gate` CI job |

## Usage

### CLI

```bash
# Analyze the current directory
ca-capability-analyzer

# Analyze a specific package directory
ca-capability-analyzer --dir code/packages/go/json-lexer

# Resolve net effects using a validated offline export bundle prepared for this package/context
ca-capability-analyzer --dir code/packages/go/board-vm-client --type-exports /private/tmp/go-type-exports

# Verbose: show detected capabilities even when passing
ca-capability-analyzer --dir code/packages/go/json-lexer --verbose
```

### Exit Codes

| Code | Meaning |
|------|---------|
| `0` | All detected capabilities are declared; no banned constructs |
| `1` | Findings are undeclared, coarse, or could not be parsed |
| `2` | Tool, manifest, or type-export error |

### Output Format

```
lexer.go:42: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go
main.go:7: [CAP002] banned construct: import "C" (CGo)
```

Findings within each scope are ordered by normalized source path, physical byte
offset, source namespace, alias rank among equivalent namespace/path keys, and
semantic fields. Relative sources precede absolute sources when normalized
path and offset match. These internal identity fields do not change displayed
file names or line numbers. Distinct source events on the same displayed line
remain separate.

## Capability Detection Rules

### Import-level rules

| Import Path | Detected Capability |
|---|---|
| `"net/http"` | `net:*:*` |
| `"os/exec"` | `proc:exec:*` |
| `"crypto/rand"` | `rand:read:*` |

### Call-level rules

| Package | Functions | Detected Capability |
|---|---|---|
| `"os"` | `Open`, `ReadFile`, `OpenFile` | `fs:read:*` |
| `"os"` | `Create`, `WriteFile`, `Mkdir`, `MkdirAll`, `Rename` | `fs:write:*` |
| `"os"` | `Remove`, `RemoveAll` | `fs:delete:*` |
| `"os"` | `ReadDir`, `Stat`, `Lstat` | `fs:list:*` |
| `"os"` | `Getenv`, `Environ`, `LookupEnv` | `env:read:*` |
| `"time"` | `Now`, `Sleep` | `time:read:*` |
| `"fmt"` | `Print`, `Println`, `Printf` | `stdout:write:*` |
| `"math/rand"` | top-level `Int`, `Intn`, `Int31[n]`, `Int63[n]`, `Uint32`, `Uint64`, `Float32`, `Float64`, `ExpFloat64`, `NormFloat64`, `Perm`, `Shuffle`, `Read` | `rand:read:*` |
| `"math/rand/v2"` | top-level `Int`, `IntN`, `Int32[N]`, `Int64[N]`, `Uint`, `UintN`, `Uint32[N]`, `Uint64[N]`, `N`, `Float32`, `Float64`, `ExpFloat64`, `NormFloat64`, `Perm`, `Shuffle` | `rand:read:*` |

The `math/rand` rules cover only the auto-seeded global source. A generator
built from a seed you pass in, `rand.New(rand.NewSource(42))`, is
deterministic, and its methods are never reported. An unaliased
`math/rand/v2` import binds `rand`, not `v2`: major-version suffixes are
skipped when deriving an import's name.

The low-level `net` package is analyzed by operation. A resolved dial is
`net:connect:<host>:<port>`, a resolved listener is
`net:listen:<host>:<port>`, and direct host discovery is `net:dns:<host>`.
Ordinary DNS resolution performed to complete a dial remains part of
`net:connect`. `LookupPort` is a coarse `net:*:*` finding until its effect is
specified. Pure type, address-formatting, and error-inspection uses of `net`
add no network authority. Without an offline type-export bundle, operations
that cannot be classified from syntax remain coarse and fail closed. A coarse
`net:*:*` finding cannot be authorized by a v1 manifest.

Network targets are compared by host and port. `*:*` permits any destination;
`127.0.0.1:*` permits any loopback port but does not cover an unknown or foreign
host. IPv6 literals use canonical bracketed host/port notation. Authorized
detections remain visible in the analysis result.

### Production and test scopes

`AnalyzeScopes` reports production and `_test.go` findings separately.
Production uses `required_capabilities.json`; tests use the analyzer-only
`required_test_capabilities.json`. A test declaration cannot authorize
production code and is never read by capability generation. Missing test
metadata is an empty declaration set, so any test-side effect still fails.
Both manifests are validated strictly and must name the package identity in
its regular `go.mod`.

`AnalyzeDir` keeps its existing function signature and returns the all-scope
result. The CLI has no partial-scope mode: both scopes must pass. `--verbose`
prints authorized detections from both scopes.

### Bounded private helper summaries (A1)

The analyzer can carry a proven network acquisition through eligible direct
calls to private package-level helpers. A helper is eligible only when it is
source-present, non-generic, non-variadic, type-correct in its scope, and called
through a direct identifier that resolves to that exact Go object. The analyzer
first inventories every helper reference across admitted production, internal
test, and external test contexts. It then propagates the complete acquisition
token—scope, source file, byte offset, handle kind, action, exact target, and
result position—through supported parameters and result positions. Precision
is discharged per typed use after every caller and use obligation is classified.

This is bounded flow analysis, not general pointer or call-graph analysis.
Exported helpers such as `OpenSession`, indirect or selector calls, function
values, generic or variadic helpers, recursive calls, caller-owned connections,
unknown or mixed origins, mutable or escaping storage, unsupported results,
cross-scope uses, closures, goroutines, `defer`, `t.Cleanup`, callbacks, and
helper-mediated `bufio`/`io` adapters remain coarse. The `DialTCP` to exported
`OpenSession` edge and owner fields/readers are outside A1. Existing direct
`net.Listener.Accept` behavior is unchanged; A1 does not transfer an accepted
connection through a helper or create a new acquisition grant. Coarse `net:*:*`
findings remain non-authorizable.

The seven per-scope summary limits are 128 bodies, 4,096 caller-inventory
entries, 512 direct callsites, 4,096 tracked object uses, 32 slots per body,
8 forwarding hops per token path, and 65,536 transfer-work units. Separate
scratch caps allow 65,536 origin-state slot/token pairs and 65,536 result-use
index entries per source scope. Exceeding any limit disables affected A1
precision and reports a deterministic nonpassing diagnostic while retaining
recognized acquisitions and coarse findings. The five additive limits (bodies,
caller inventory, direct callsites, tracked uses, and transfer work) aggregate
across checker contexts owned by the same source scope. Production and tests
remain separate owners; tracked slots stay per body and forwarding hops per
token path.

Findings retain the deterministic order described above, with helper-origin and
token fields used as semantic tie keys. `//line` directives do not change
physical ordering. Distinct uses on one line remain separate events even when
their rendered lines are equal.

### Special patterns

| Expression | Detected Capability |
|---|---|
| `os.Stdout.Write(...)` | `stdout:write:*` |
| `os.Stderr.Write(...)` | `stdout:write:*` |
| `os.Stdin.Read(...)` | `stdin:read:*` |
| `fmt.Fprintf(os.Stdout, ...)` | `stdout:write:*` |
| `fmt.Fprintf(os.Stderr, ...)` | `stdout:write:*` |
| `go f()`, `go func() { ... }()` | `thread:spawn:*` |

Every `go` statement starts a goroutine, which is D21's `thread:spawn`. Start
one through `cage.Spawn` or a generated `op.Thread.Spawn` to keep it inside
the cage; their own `go` statements carry `//nolint:cap`.

## Banned Constructs

These are blocked by default because they defeat static capability analysis entirely.
Two FFI-style constructs can be explicitly opted into: `import "C"` requires both
`banned_construct_exceptions` for `import "C"` and an `ffi:call:*` capability, and
`plugin.Open` requires both a `banned_construct_exceptions` entry for `plugin.Open`
and an `ffi:load:*` capability. The remaining constructs stay hard-blocked.

| Construct | Why It's Banned |
|---|---|
| `unsafe.Pointer(expr)` | Bypasses Go's type system; can forge interface values, read arbitrary memory |
| `import "C"` | CGo calls arbitrary C code; bypasses the entire capability system |
| `plugin.Open(path)` | Loads arbitrary shared libraries at runtime; no capability tracking possible |
| `reflect.Value.Call(...)` | Calls functions by name dynamically; invisible to the static analyzer |
| `reflect.Value.CallSlice(...)` | Same as above |
| `reflect.Value.MethodByName(...)` | Same as above |
| `//go:linkname` | Reaches into unexported symbols; defeats encapsulation |

### Explicit FFI opt-in

If a package genuinely needs a reviewed native bridge, it must declare both:

1. A matching `ffi` capability in `capabilities`
2. A matching `banned_construct_exceptions` entry

Example for `cgo`:

```json
{
  "capabilities": [
    {
      "category": "ffi",
      "action": "call",
      "target": "libbarcode_renderer",
      "justification": "Calls a reviewed native bridge."
    }
  ],
  "banned_construct_exceptions": [
    {
      "construct": "import \"C\"",
      "language": "go",
      "justification": "Uses cgo to call the reviewed native bridge."
    }
  ]
}
```

## Exemptions

Three categories are never flagged:

1. **`gen_capabilities.go`** — The exact basename is excluded by the analyzer's existing policy. This is a trusted-generator assumption: the analyzer does not inspect that file's raw calls, so analyzer results do not establish its safety or provide a whole-source security result.

2. **`//nolint:cap` annotation** — A line with this comment is explicitly suppressed. Used in generated code and tested workarounds.

3. **Operations system calls** — `op.File.ReadFile(...)`, `op.Net.Connect(...)`, `op.Time.Now(...)` etc. are already routed through the capability-checked Operations system.

## Library Usage

The analyzer can be imported as a library (all exported symbols are in `package main`):

```go
result, err := capaanalyzer.AnalyzeDir("/path/to/package")
if err != nil { log.Fatal(err) }

for _, v := range result.Violations {
    fmt.Println(v.Format())
}

if !result.Passed() {
    os.Exit(1)
}
```

Key exported types and functions:

```go
// Full pipeline: walk directory, parse, detect, cross-reference manifest.
func AnalyzeDir(dir string) (*AnalysisResult, error)

// Pure AST analysis — no filesystem access. Useful for testing.
func DetectCapabilities(fset *token.FileSet, files map[string]*ast.File) []DetectedCapability

// Banned construct detection for a single file.
func DetectBanned(fset *token.FileSet, f *ast.File, filename string) []BannedConstruct

// Independent production and test verdicts; precise net results use explicit exports.
func AnalyzeScopes(dir string) (*ScopedAnalysisResult, error)
func AnalyzeScopesWithTypeExports(dir, bundle string) (*ScopedAnalysisResult, error)

// Manifest loading: reads required_capabilities.json and returns declared set.
func LoadManifest(dir string) (map[CapabilityString]bool, error)

// Rich manifest loading: declared capabilities + banned-construct exceptions.
func LoadManifestData(dir string) (*ManifestData, error)
```

The optional `--type-exports` bundle is a caller-supplied trust boundary. The
qualified build caller must create a fresh private bundle with the pinned Go
toolchain for the exact admitted sources and build context. The analyzer
validates the package/source/context digest, import closure, and archive hashes,
then type-checks through a closed `importer.ForCompiler` lookup. It does not
call `go list`, fetch modules, or fall back to a default importer. A
self-consistent bundle from target source or a previous run is not trusted
provenance.

## Test Coverage

- Coverage is measured by the package's `go test -cover` BUILD command.
- Tests cover capability detection, banned constructs, scope manifests, offline type exports, and CLI behavior.
- Call-level and import-level rules are tested individually
- All 5 banned construct categories tested individually
- Integration tests via the scoped APIs and `AnalyzeDir` on real temporary packages

## Current qualification status

The A1 change is the open #20942 successor based on analyzer #20918, which is merged to `main`. No terminal current-head CI qualification has been observed for #20942; its required checks remain pending. Parent PR #20918 Windows job 146029892308 reported the analyzer built; that result applies to the parent source, not this refreshed #20942 candidate. An earlier four-package run on source/tests `132bb67e` measured 84.9% statement coverage overall (83.0% for the analyzer), below the repository's 95% library target; that measurement does not qualify this refreshed current-main candidate. No coverage threshold, SDK adoption, runtime jail, release tier, formal proof, or scanner PASS is claimed. The Board VM SDK's exported owner handoff, fields, readers, callbacks, accepted-connection transfers, and helper-mediated adapters require separately reviewed A2/B work and a fresh exact-source all-scope scan before any SDK adoption claim.

## Dependencies

**None.** Uses only the Go standard library:
- `go/ast`, `go/build`, `go/importer`, `go/parser`, `go/token`, `go/types` — source admission and closed type analysis
- `crypto/sha256`, `encoding/hex`, `encoding/json` — bundle and manifest validation
- `context`, `os`, `os/exec`, `path/filepath`, `runtime` — isolated build-time export preparation
- `strings`, `fmt`, `flag`, `net`, `io` — analysis and utility

This zero-dependency design means the analyzer can run in any CI environment with only a Go toolchain.

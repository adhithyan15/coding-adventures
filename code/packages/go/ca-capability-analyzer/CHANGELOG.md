# Changelog

## [Unreleased]

### Added

- `AnalyzeScopes` reports independent production and `_test.go` verdicts using
  strict production and analyzer-only test manifests. `AnalyzeDir` and the CLI
  continue to check both scopes; `--verbose` retains authorized detections.
- Resolved `net` operations are classified as target-aware connect, listen, or
  direct DNS effects. Unresolved effects remain non-authorizable coarse
  findings. Offline standard-library exports are prepared by a separate pinned
  Go helper and consumed through a closed `go/types` importer.
- Scope manifests now require exact schema property names and enums, and use
  Unicode scalar counts for schema minimum lengths. The export helper admits
  only standard-library import roots before passing imports to `go list`;
  analysis binds direct roots and hashes to the admitted source snapshots.
- Typed analysis treats unknown network-handle escapes and dot-imported
  function values conservatively. The established exact `gen_capabilities.go`
  basename remains outside analyzer findings under a trusted-generator
  assumption; no claim is made about that file's contents.
- The analyzer package BUILD fronts compile, vet, cover, and run race tests for
  the analyzer and its export-preparation helper.
- The Windows build-front regression test now prints the expected and observed
  candidate paths, argument fields, byte strings, and comparison results when
  its existing binding or candidate-order assertion fails. Its checks remain
  unchanged.
- The Windows build-front test now derives its candidate, binding, log, and
  broken-first paths from the native long spelling of one owned temp directory.
  This preserves exact path comparisons when `t.TempDir()` returned an 8.3
  alias and the Windows PATH resolver reports the long spelling.
- A1 adds bounded provenance summaries for eligible, private, same-scope,
  direct, acyclic helper calls. It inventories exact typed helper uses and
  carries full acquisition tokens through supported parameter and result
  positions. Unsupported owners, adapters, callbacks, captures, mutable or
  unknown origins, cross-scope uses, recursion, and exhausted budgets stay
  coarse. The five additive limits aggregate across checker contexts owned by
  one source scope; production and test owners remain separate. Tracked slots
  stay per body and forwarding hops per token path.
- A1 extends the established canonical finding order with helper-origin and
  token tie keys. Distinct same-line source uses remain separate events, and
  CAP001 and CAP002 entries stay ordered together by source position.
- This analyzer increment is the #20942 successor based on #20918, which is
  merged to `main`. No terminal current-head CI qualification has been observed
  for #20942; required checks remain pending. Parent Windows analyzer job
  146029892308 reported the analyzer built; that result applies to the parent
  source, not this refreshed #20942 candidate. An earlier four-package run on
  source/tests `132bb67e` measured 84.9% statement coverage overall (83.0% for
  the analyzer), below the 95% library target; that measurement does not qualify
  this candidate. No Board VM
  SDK adoption or scanner PASS is claimed; A2/B scope remains outstanding.

- D21's nondeterminism categories (VER00 §6.3). Manifests accept the
  25-pair taxonomy (`rand:read`, `thread:spawn`, `thread:message`,
  `ui:read`, `ui:write`, `ui:event` are new) and still reject cross-pairs.
- Unseeded randomness is detected as `rand:read:*`: any `crypto/rand`
  import, and the top-level functions of `math/rand` and `math/rand/v2`,
  which draw from the auto-seeded global source. Seeded generators are not
  reported.
- Every `go` statement is detected as `thread:spawn:*`, unless its line
  carries `//nolint:cap`.

### Fixed

- The public-pipeline regression test built its analyzer binary as
  `ca-capability-analyzer` with no `.exe`. On Windows `os/exec` cannot start
  an extensionless path (it only tries the PATHEXT suffixes), so every CLI
  run failed before the program started and read as `exit=-1` with empty
  output. Both tests that build and then run the CLI now name the binary
  through one `hostExecutableName` helper, which appends `.exe` on Windows;
  `hostGoTool` uses it too. No assertion changed.
- Ordinary findings now sort by normalized path, physical byte offset, source
  namespace, alias rank among equivalent keys, and semantic fields. Relative
  sources precede absolute sources on an equal normalized path and offset.
  Deduplication now retains namespace and alias rank, so distinct same-line
  source events remain distinct while exact duplicate AST reports still collapse.
- Linux/amd64 module tests, build, vet, and race coverage passed across four
  packages. Analyzer statement coverage is 90.22% (1,660/1,840); combined
  module coverage is 88.27% (2,266/2,567), below the 95% library target. The
  profile does not count separately spawned CLI binaries. Native Windows/macOS
  CI and broader repository Warrant qualification remain pending.

- Resolve nondeterminism test directories before deriving analyzer paths on
  macOS. Check the invalid capability-pair diagnostic in the refusal case.

- Analyzer tests now resolve newly owned temporary roots before deriving fixture
  inputs and bundle paths. This accommodates macOS `/var` aliases while keeping
  production link checks and intentional symlink-negative fixtures unchanged.
- Host-context tests now select the conflicting architecture feature for the
  active Go target, including `GOARM64` on arm64, instead of assuming amd64.

- Windows private-parent DACL inspection now keeps API output addresses as
  `unsafe.Pointer`, bounds each allow ACE's complete SID before parsing it, and
  releases the security descriptor on every post-success return path. The
  Windows cross-target gate runs vet and compiles the Windows tests; native
  Windows execution remains a separate qualification.
- Analyzer and export preparation now share one bounded in-memory `go.mod`
  parser. Malformed, duplicate, quoted incorrectly, or misplaced module and Go
  version directives fail closed; valid quoted directives and trailing line
  comments are handled consistently without invoking `go` during analysis.
- An unaliased import with a major-version suffix (`math/rand/v2`) was
  recorded under the name `v2`, so calls through its real name `rand` were
  never matched. The suffix is now skipped, as the Go toolchain does.
- Caller-provided network handles remain coarse even when reassigned from a
  recognized dial later in the function. Dot-imported interface-function
  values and resolver method expressions also fail closed; UDP `WriteTo`
  remains coarse because each call supplies its own destination.
- Offline dot-import analysis treats unresolved exported net values as coarse
  unless their pure function or type-only use is recognized. Precise handle
  origin is limited to one-time, nonescaping function-local bindings; package
  variables, reassigned handles, and address-taken locals remain coarse.

### Security

- Reject unknown and invalid cross-category capability pairs while loading a
  manifest, before exact or wildcard declarations enter the analyzer.
- Conform the embedded 19-pair table to the shared language-neutral Spec 13
  taxonomy fixture.

## [1.0.2] - 2026-04-13

### Security

- **Explicit FFI opt-in for Go**: `import "C"` and `plugin.Open` are no longer
  treated the same as the irreducibly dangerous constructs. They remain blocked
  by default, but packages may now opt in explicitly by declaring both a matching
  `banned_construct_exceptions` entry and the corresponding `ffi` capability
  (`ffi:call:*` for `import "C"`, `ffi:load:*` for `plugin.Open`).

- **`LoadManifestData`**: Added a richer manifest loader that returns both declared
  capabilities and `banned_construct_exceptions`, while keeping `LoadManifest`
  as a compatibility helper for callers that only need declared capabilities.

- **CAP002 guidance**: Violations for partially-declared FFI constructs now explain
  the missing opt-in step, so packages know whether they still need the manifest
  exception, the `ffi` capability, or both.

## [1.0.1] - 2026-03-26

### Security

- **`isNolintLine`**: Tightened `//nolint:cap` matching from substring to exact-token.
  Previously `//nolint:capfoo` would suppress detection; now only `cap` as an exact
  linter token (comma-separated, trimmed) is accepted. Multi-linter form
  `//nolint:cap,errcheck` still works correctly.

- **`LoadManifest`**: Replaced fragile error-string substring matching for
  file-not-found detection with `errors.Is(err, os.ErrNotExist)`, which is
  locale-safe and works correctly through the Operations system error chain.

- **`AnalyzeDir`**: Parse errors are now surfaced as warnings in `result.ParseErrors`
  (printed to stderr by the CLI) instead of silently skipping files. Silent skips
  could produce a false-clean exit code 0 for files containing violations.

- **`isOperationsCall`**: Expanded comment to explicitly document the heuristic
  limitation (name-based, not type-based) and its security implications, so future
  maintainers understand the known bypass vector.

- **`detectReflect`**: Expanded comment to document the false-positive risk (any
  `.Call()` method in a file that imports `reflect`) and justify the design tradeoff
  (false positives preferable to false negatives for a security gate).

- **`contains()` helper removed**: Replaced the hand-rolled substring search in
  `manifest.go` with `strings.Contains` (from stdlib) at all call sites in test files.
  The custom implementation was correct but unnecessary.

## [1.0.0] - 2026-03-26

### Added

- Initial implementation of `ca-capability-analyzer` — a Go static analysis tool
  for enforcing capability manifest discipline (spec 13, Layer 3/4).

- **`DetectCapabilities`**: pure AST-based detection of raw OS capability usage.
  Accepts parsed `map[string]*ast.File` for in-memory testing (no filesystem needed).
  Detects 22 call-level rules and 3 import-level rules across 8 capability categories.

- **`DetectBanned`**: detection of 5 categories of unconditionally banned constructs:
  `unsafe.Pointer` conversions, `import "C"` (CGo), `plugin.Open`, `reflect.Value`
  dynamic dispatch (`Call`, `CallSlice`, `MethodByName`), and `//go:linkname` directives.

- **`LoadManifest`**: loads `required_capabilities.json` from a directory and returns
  the declared capability set as a map. Returns empty map (not error) when no manifest
  exists, which is the correct baseline for pure-computation packages.

- **`AnalyzeDir`**: full analysis pipeline — walk directory, parse `.go` files, run
  detectors, load manifest, cross-reference, produce `AnalysisResult` with violations.

- **`run()` + `main()`**: CLI entry point with `--dir` and `--verbose` flags.
  Exit codes: 0 (pass), 1 (violations), 2 (tool error).

- **Error codes**:
  - `CAP001`: undeclared capability. Fix: add the capability to `required_capabilities.json`
    and regenerate `gen_capabilities.go`.
  - `CAP002`: banned construct. Fix: remove the construct; no manifest entry can authorize it.

- **Exemptions**:
  - `gen_capabilities.go` files are entirely skipped.
  - Lines with `//nolint:cap` annotation are suppressed.
  - Calls via `op.File.*`, `op.Net.*`, `op.Time.*`, `cage.ReadFile`, etc. are exempt
    (already routed through the Operations system).

- **Capability rules** covering all 8 categories in the taxonomy:
  - `fs:read:*` — os.Open, os.ReadFile, os.OpenFile
  - `fs:write:*` — os.Create, os.WriteFile, os.Mkdir, os.MkdirAll, os.Rename
  - `fs:delete:*` — os.Remove, os.RemoveAll
  - `fs:list:*` — os.ReadDir, os.Stat, os.Lstat
  - `net:*:*` — import "net", import "net/http"
  - `proc:exec:*` — import "os/exec"
  - `env:read:*` — os.Getenv, os.Environ, os.LookupEnv
  - `time:read:*` — time.Now, time.Sleep
  - `stdout:write:*` — fmt.Print/Println/Printf, os.Stdout.Write, fmt.Fprintf(os.Stdout,...)
  - `stdin:read:*` — os.Stdin.Read

- **Special-case detection** for multi-level selector patterns:
  - `os.Stdout.Write(...)` and `os.Stderr.Write(...)`
  - `os.Stdin.Read(...)`
  - `fmt.Fprintf(os.Stdout/os.Stderr, ...)`

- **Aliased import support**: detects capabilities through renamed imports
  (`import myfmt "fmt"` + `myfmt.Println()` → `stdout:write:*`).

- **98.2% test coverage** via 70+ test cases. All individual rules, exemptions,
  banned constructs, manifest scenarios, and CLI exit codes tested.

- **Zero external dependencies**: stdlib only (`go/ast`, `go/parser`, `go/token`,
  `encoding/json`, `os`, `path/filepath`, `strings`, `fmt`, `flag`).

- **`required_capabilities.json`**: declares `fs:read:*` — the analyzer reads `.go`
  source files and `required_capabilities.json` manifests from analyzed packages.

- **`gen_capabilities.go`**: auto-generated by `capability-cage-generator`, providing
  the Operations system infrastructure for the analyzer's own filesystem reads.

- `BUILD` and `BUILD_windows`: `go test ./... -v -cover`
- `README.md`: usage guide, capability rule tables, banned construct reference
- `CHANGELOG.md`: this file

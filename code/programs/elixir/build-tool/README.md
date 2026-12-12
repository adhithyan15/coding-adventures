# Build Tool (Elixir)

An incremental, parallel monorepo build system written in Elixir. This is a full port of
the Go build tool, preserving the same architecture, flags, and behavior while leveraging
Elixir's OTP patterns (Agent, Task) and the BEAM's lightweight concurrency model.

## How it fits in the stack

The `coding-adventures` monorepo contains build tool implementations in multiple languages:

| Language | Purpose |
|----------|---------|
| **Go** | Primary build tool — compiles to a single static binary |
| **Python** | Educational implementation — demonstrates the algorithm in a scripting language |
| **Ruby** | Educational implementation — idiomatic Ruby with gems |
| **Elixir** | This package — OTP-native implementation using Agent and Task |

Implementations share a build-tool contract, but individual engines adopt its
portable source, dependency, and native-authority boundaries in separate
reviewed slices. This Elixir engine now uses the checked package-local Source
Inputs v1 registry and Hashing v1 package digest; its dependency digest and
native retained-handle snapshot contracts are not yet at parity.

## Architecture

The build tool follows an 11-step pipeline:

Discovery's package-local test reads the complete shared language-registry
fixture directly. It checks 29 BUILD records against 25 expected packages:
exact bucket languages, distinct `packages/` versus `programs/` identities,
unknown buckets, generated-tree exclusion, and near-case source paths. The
fixture-to-build-tool CI map selects this Elixir suite when the registry
fixture changes. Discovery also projects the checked Windows-override and
variant-without-canonical cases: only an exact canonical `BUILD` creates a
package, while `BUILD_windows` replaces its recipe on real Windows hosts.
The Windows test confirms the emitted plan keeps the selected shell command
rather than evaluating the canonical Starlark fallback.

Discovery now rejects two physical roots with the same qualified identity
before dependency resolution. Its typed `DUPLICATE_PACKAGE_IDENTITY` error
lists sorted `code/`-relative paths without the checkout root; the CLI prints
that diagnostic and exits with status 2. A package-local test projects the
checked neutral duplicate fixture as data. These package-local fixture tests
do not yet register an Elixir conformance adapter; native symlink/no-follow
policy retains a separate owner.

1. **Find repo root** — walk up looking for `.git`
2. **Discover packages** — recursive walk requiring canonical `BUILD`, then
   selecting the host-specific recipe override
3. **Filter by language** — optional `--language` flag
4. **Resolve dependencies** — parse `pyproject.toml`, `.gemspec`, `go.mod`, `package.json`, `Cargo.toml`, `mix.exs`
5. **Git-diff change detection** — `git diff --no-renames --name-only -z` against a base ref
6. **Hash packages** — SHA256 of source files and transitive dependency hashes
7. **Load cache** — JSON-based build cache (fallback when git diff unavailable)
8. **Dry-run check** — report what would build and exit
9. **Execute builds** — parallel execution by dependency level using `Task.async_stream`
10. **Save cache** — atomic write to `.build-cache.json`
11. **Print report** — fixed-width table of results

## Modules

| Module | Responsibility |
|--------|---------------|
| `BuildTool.CLI` | Escript entry point, argument parsing, orchestration |
| `BuildTool.Discovery` | Recursive directory walk to find `BUILD` files |
| `BuildTool.DirectedGraph` | Inline DAG implementation (Kahn's algorithm, affected nodes) |
| `BuildTool.GraphDiff` | Bounded, process-free neutral graph and diff selection |
| `BuildTool.Resolver` | Parse dependency metadata, build the dependency graph |
| `BuildTool.GitDiff` | Git-based change detection |
| `BuildTool.GlobMatch` | Bounded Unicode-scalar portable-glob matching |
| `BuildTool.SourceInputRegistry` | Immutable generated package-local source selector and registry digest |
| `BuildTool.Hasher` | Hashing v1 package-source frames and legacy dependency hashing |
| `BuildTool.Cache` | Agent-based JSON build cache with atomic writes |
| `BuildTool.Executor` | Parallel build execution with progress tracking |
| `BuildTool.Reporter` | Fixed-width report table formatting |
| `BuildTool.ToolchainDetection` | Bounded process-free CI toolchain decisions |
| `BuildTool.Validator` | Pure build-contract, orphan-crate, and tracked-artifact validation |
| `BuildTool.TrackedArtifactUnicode17` | Generated, source-embedded Unicode 17 policy tables |

## Usage

### Build and run as escript

```bash
mix deps.get
mix escript.build
./build_tool --root /path/to/repo
```

### Common flags

```bash
# Rebuild everything
./build_tool --force

# Show what would build without executing
./build_tool --dry-run

# Build only Python packages
./build_tool --language python

# Limit parallel jobs
./build_tool --jobs 4

# Custom diff base
./build_tool --diff-base origin/develop
```

### All flags

| Flag | Default | Description |
|------|---------|-------------|
| `--root` | auto-detect | Repo root directory |
| `--force` | `false` | Rebuild everything regardless of cache |
| `--dry-run` | `false` | Show what would build without executing |
| `--jobs` | CPU count | Max parallel jobs |
| `--language` | `all` | Filter to a specific language |
| `--diff-base` | `origin/main` | Git ref to diff against |
| `--cache-file` | `.build-cache.json` | Path to cache file |

## Rust dependency resolution

Rust resolution reads path entries from every Cargo table that is compiled
into the crate: `[dependencies]`, `[build-dependencies]` (and the legacy
`build_dependencies`), and the same tables under `[target.<cfg>.…]` for any
cfg, quoted or a bare triple, as a union over all targets. Entries count both
as inline tables (`name = { path = "..." }`, whose arrays may continue onto
later lines) and as `[dependencies.name]` sub-tables with a `path = "..."`
key. A `package = "..."` rename is authoritative. The crate name is matched,
ASCII-lowercased, against each Rust package's directory name and declared
`[package]` `name`; a WASM wrapper is known only by its declared name, so its
own dependency on the Rust crate it wraps is not a self-edge. Dev-dependencies
in every form, `[patch]`, `[replace]`, `[workspace]`, package metadata,
features, comments, and registry-only dependencies never create edges.
Field and sub-table keys may be bare or quoted (`"path" = "..."`),
continuation lines are joined in linear time, and a crate that resolves
itself is a `DEPENDENCY_SELF_EDGE` error
(`BuildTool.Resolver.DependencySelfEdgeError`, exit status 2).
`BuildTool.Resolver.cargo_link_dependency_names/1` walks the manifest's bytes
(not graphemes, so CRLF splits correctly) with the line procedure of the Rust
paragraph of `code/specs/build-tool-conformance.md`; `test/resolver_test.exs`
pins it with the Go reference's 57 shape cases, and it returns the same
dependency names as the Go reference reader for all 1,650 tracked
`Cargo.toml` files (checked 2026-11-02).

## Toolchain detection

`BuildTool.ToolchainDetection.evaluate_snapshot/5` evaluates caller-supplied,
in-memory BUILD fronts against the shared language-neutral contract. It selects
the exact platform front, parses only canonical `# needs-toolchain: NAME`
records, preserves first-seen ordering while deduplicating, and returns the
complete 16-key toolchain registry. Scheduled-package filtering, forced-full
selection, forced CI toolchains, shared `cpp`, `dotnet`, and `rust` mappings,
stable unsupported diagnostics, CRLF handling, and byte, line, and aggregate
resource ceilings match the neutral fixtures.

Production discovery retains the raw bytes of the already selected platform
BUILD file. Both `--detect-languages` and emitted plans use the same pure
evaluator, so declarations affect only scheduled packages and toolchain-scoped
CI workflow changes are unioned without granting the evaluator filesystem,
Git, process, environment, network, credential, or execution authority.

## Orphan-crate validation

`BuildTool.Validator.validate_orphan_crate_snapshot/1` accepts one closed,
caller-supplied snapshot of Cargo manifest directories, relevant BUILD states,
and `code/BUILD-EXEMPTIONS` records. It returns the shared validation result and
deterministically ordered diagnostics without enumerating a checkout, opening a
path, invoking Git, reading environment state, launching a process, or using
the network.

Coverage is component-wise: a runnable BUILD in the manifest directory or an
ancestor through `code/` covers the manifest, and a nearer empty BUILD cannot
mask a runnable ancestor. Exact artifact components such as `target`,
`node_modules`, `_build`, `deps`, `.build`, `dist-newstyle`, and `.cargo` stay
outside the bounded scan. Uncovered manifests produce unlisted or empty-BUILD
diagnostics unless a valid active `EXCLUDED` or `PENDING` record applies.

Exemption paths use the same portable, host-independent path policy on every
platform. Unsafe values are redacted to `code/BUILD-EXEMPTIONS`; aliases are
detected with the generated Unicode 17 NFC and full-fold tables; Windows
reserved names use the generated full-uppercase table; and blank reasons match
Python's exact whitespace set. Stale exemptions remain visible, while the
result separately reports the count of valid non-stale `PENDING` entries.

## Tracked-artifact validation

`BuildTool.Validator.validate_tracked_artifact_snapshot/1` accepts bounded,
caller-supplied index records and returns deterministic diagnostics without
opening paths, invoking Git, reading environment state, launching a process, or
using the network. The `/2` form also accepts the required Unicode version and
rejects anything other than `17.0.0` before inspecting the entries.

The validator lexically normalizes separators, rejects unsafe portable paths,
redacts invalid paths to `repository`, and rejects every exact, nested, case,
or Unicode compatibility alias of a `node_modules` component. Safe forbidden
paths remain visible, entry kinds are inert metadata, and diagnostics sort by
Unicode scalar values plus canonical detail text.

`BuildTool.TrackedArtifactUnicode17` is generated from exact size- and
SHA-256-pinned Unicode Consortium inputs. It provides NFC, NFKC, full default
case folding, NFKC-fold, and full uppercase without inheriting the installed
Elixir or Erlang runtime's Unicode tables. From the repository root, regenerate
and byte-check every language target with:

```bash
(cd code/programs/typescript/build-tool && npm ci)
python code/scripts/generate_tracked_artifact_unicode17.py
python code/scripts/generate_tracked_artifact_unicode17.py --check
```

The generator runs emitted Python, TypeScript, Ruby, and Elixir code over every
official normalization, case-folding, and unconditional uppercase vector plus
the Unicode 17 version sentinels. The generated data is redistributed under the
Unicode License v3; the complete notice is shipped as `UNICODE-LICENSE.txt`.
CI repeats the real emitted-Elixir check on the pinned Elixir 1.18.4 / OTP
27.3.4.11 toolchain with
`--check --self-check-runtime elixir`; omitting `--self-check-runtime` retains
the default local gate across every emitted runtime.

## Portable glob matching

`BuildTool.GlobMatch` implements the shared process-free portable-glob
contract over Unicode scalars. It supports segment-local `*` and `?`,
whole-segment `**`, Python-fnmatch character classes, leading-`!` negation,
ascending ranges, literal edge hyphens, literal leading `]`, and unmatched `[`.
Descending ranges and the ambiguous operators `--`, `&&`, `~~`, and `||`
raise one stable typed error before any candidate can short-circuit validation.

Pattern parsing is linear: closing brackets are indexed once. Path and segment
matching use rolling-row dynamic programs, so adversarial star and globstar
near-misses evaluate each state in their bounded rectangles once. Git-diff
selection and strict hashing compile every declared source pattern before
checking a BUILD-file fast path, an earlier matching pattern, or the package
filesystem. Patterns remain inert strings; matching adds no filesystem, Git,
process, environment, network, credential, or execution authority.

## Process-free graph and diff selection

`BuildTool.GraphDiff.evaluate_graph/1` and
`BuildTool.GraphDiff.evaluate_diff_selection/1` accept only caller-owned,
already-materialized values. They do not read fixture paths or the checkout,
invoke Git, inspect the environment, launch a process, access the network, use
credentials, consult a clock, or introduce execution authority. Fixture JSON
decoding remains in the native test suite.

The graph operation validates at most 4,096 unique qualified package names and
16,384 unique prerequisite-to-dependent edges before emitting canonical sorted
edges and deterministic prerequisite-first levels. A cycle, including one
beside a ready disconnected component, returns only `GRAPH_CYCLE` and no
partial schedule.

Diff selection validates package roots, exact source modes, portable globs,
forced seeds, graph closure, and the optional domain-separated repository
source-input boundary before selection. Strict globs use the same memoized
Unicode-scalar matcher described above. Exact recursive BUILD fronts cost no
match work; every other changed path below a strict package root charges the
complete declared pattern product. The evaluator preflights the whole request
against the exact 50,000,000-unit ceiling before matching, then returns sorted
changed, dependent-closed affected, and prerequisite-only package lists.
Unknown paths follow the explicit `all` or `error` policy. Every structural,
boundary, work-limit, cycle, or unknown-path failure is all-or-error and cannot
leak a forced or locally matched partial selection.

Before canonical boundary encoding or digest work, an iterative object-graph
guard admits at most 16 levels, 65,536 JSON values, 4,096 non-empty containers,
and 16 MiB of aggregate UTF-8 string data, including object keys. It rejects
non-JSON values and shared or cyclic container identity where the BEAM can
represent it, preventing a compact shared DAG from expanding during canonical
encoding. Folded package-root ancestry is checked with a segment trie rather
than lexical adjacency, so punctuation between an ancestor and descendant and
Unicode full-fold aliases cannot make package ownership ambiguous.

The native suite dynamically discovers and pins the complete shared roster of
eight graph and twelve diff-selection fixtures. This includes strict character
classes, exact BUILD fronts, the at-limit and over-limit Unicode-scalar cases,
and one shared Rust workspace input selecting both registered Swift consumers
in deterministic order while excluding the unregistered peer. This evidence
does not claim that the Elixir front door is a neutral conformance adapter.

## Source hashing v1

Package source selection uses the checked language-neutral source-input
registry, including exact generated-directory pruning and package-local
language exceptions. A deterministic generated Elixir module embeds the full
registry bytes; because it is an `.ex` file, changes to the projection also
change the build tool's own package digest. Refresh it from the neutral fixture
after a registry change, and check for drift before committing:

```bash
python scripts/sync_source_input_registry.py
python scripts/sync_source_input_registry.py --check
```

The package hash frames sorted repository-relative paths and raw file contents
with 64-bit big-endian lengths before SHA-256. Native reads are streamed under
candidate, depth, and package-byte limits, and an opened file must retain the
identity observed by the collector. `test/source_input_registry_test.exs`
checks the complete projection, all seven package-local neutral collection
cases, byte framing, and exact generated-name pruning. Dependency hashing and
retained-handle filesystem authority are separate conformance stages.

## Testing

```bash
mix deps.get
mix test
mix test --cover
```

`test/toolchain_detection_test.exs` dynamically consumes all 11 neutral
toolchain-detection fixtures and exercises the resource ceilings and production
snapshot boundary. `test/validator_test.exs` consumes all four language-neutral orphan-crate
fixtures and all five tracked-artifact fixtures. Focused tests cover exemption
precedence, hostile-path redaction, Python blank reasons and ASCII-JSON detail
ordering, rooted BUILD selection, Unicode 17 full-fold aliases, tracked version
drift, scalar path boundaries, pinned Unicode sentinels, and inert entry kinds.
`test/graph_diff_test.exs` dynamically consumes the exact eight graph and twelve
diff-selection fixtures through the pure production evaluator and pins the
complete case-ID roster so corpus additions cannot be skipped silently.

## Dependencies

- **Jason** — JSON encoding/decoding for the build cache
- **CodingAdventures.ProgressBar** — Live terminal progress bar (from this monorepo)

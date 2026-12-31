# Build Tool (TypeScript)

An incremental, parallel monorepo build tool implemented in TypeScript. This is a port of the Python build tool, maintaining full feature parity.

## What it does

The build tool discovers packages in the monorepo by walking the directory tree looking for BUILD files, resolves inter-package dependencies by parsing language-specific metadata files, and executes builds in parallel topological order.

Discovery classifies only the exact bucket immediately below `code/packages`
or `code/programs`. It recognizes every established and emerging implementation
lane plus the repository's execution, domain, build-language, and shared .NET
host buckets. Program identities use `language/programs/name`, specification
fixtures are excluded, and residual duplicate qualified names fail closed with
the portable `DUPLICATE_PACKAGE_IDENTITY` diagnostic and CLI exit code 2.
Generated dependency and build trees are excluded by exact, case-sensitive
directory component. This includes Cabal's `dist-newstyle` and Dune's `_build`
output without excluding similarly named source directories such as `_Build`
and `_build-example`. The shared language-registry fixture and direct
Windows-safe discovery regressions enforce these boundaries.

Source hashing independently prunes the language-neutral 27-component
generated-artifact registry before both extension and declared-source
selection. The hasher tests project both neutral source-collection fixtures,
retain exact case variants and near names, and verify that directory symlinks
or Windows junctions are not traversed. This hashing policy is intentionally
separate from discovery: a source directory such as `specs` remains eligible,
while exact `_build`, `blib`, `node_modules`, `.cargo`, and `cover` components do not
affect a package cache key.

Source selection now loads the complete checked 23-language, seven-role
source-input registry from package data beside `hasher.ts`. It includes exact
BUILD and capability inputs, language-specific root metadata, recursive
sources, scoped resources and native companions, and the two exact registered
TypeScript site roots. Declared-source mode retains required fixed inputs but
uses explicit globs for other sources; unknown languages fail before walking.
In a repository checkout, refresh the snapshot with
`node scripts/sync-source-input-registry.mjs --sync` and verify it with
`node scripts/sync-source-input-registry.mjs --check`. The maintenance script
is not part of the installed package; runtime hashing never looks for the
repository fixture. Repository-boundary shared inputs, reverse diff,
and tracked-index stability remain separate work.

Package digests sort normalized repository-relative
paths by UTF-8 bytes and frame each path and exact raw file content with
unsigned 64-bit big-endian lengths. A same-content rename therefore changes the
cache identity without incorporating an absolute checkout prefix, host locale,
decoded source text, or host metadata.

## How it fits in the stack

This is one of several build tool implementations in the monorepo (Python, Ruby, Go, Rust, Elixir, TypeScript). All implementations share the same architecture and produce identical results. The Go implementation is the primary one used in CI; the others serve as educational implementations demonstrating the same concepts in different languages.

## Architecture

| Module                          | Purpose                                                                               |
| ------------------------------- | ------------------------------------------------------------------------------------- |
| `discovery.ts`                  | Walks directory tree, finds BUILD files, infers language                              |
| `resolver.ts`                   | Parses dependency metadata, builds directed graph (Kahn's algorithm)                  |
| `gitdiff.ts`                    | Git-based change detection (`git diff --no-renames --name-only -z`)                   |
| `gitexec.ts`                    | The only way the tool starts git: hardened arguments, environment and tree-only diffs |
| `graph-diff.ts`                 | Pure bounded neutral graph and diff-selection operations                              |
| `glob-match.ts`                 | Compiled Unicode-scalar portable globs with bounded dynamic programming               |
| `hasher.ts`                     | SHA256 hashing of source files for cache-based change detection                       |
| `cache.ts`                      | JSON cache file for fallback change detection                                         |
| `executor.ts`                   | Parallel build execution respecting dependency order                                  |
| `reporter.ts`                   | Human-readable build report formatting                                                |
| `validator.ts`                  | Build-contract checks plus pure orphan-crate and tracked-artifact snapshot validation |
| `toolchain-detection.ts`        | Pure bounded extra-CI toolchain declaration evaluation                                |
| `tracked-artifact-unicode17.ts` | Generated, source-pinned Unicode 17 normalization and casing substrate                |
| `index.ts`                      | CLI entry point tying everything together                                             |

## Which git, and with what environment

Every git command goes through `src/gitexec.ts`. It finds `git` in absolute `PATH`
entries only, resolves it through symlinks, and refuses one the repository
holds or chose (including part-way through a symlink chain). Git's environment
is built from nothing, so a caller's `GIT_DIR`, `GIT_WORK_TREE` or
`GIT_INDEX_FILE` cannot redirect a pass. With no trustworthy git, the run
builds more. The module's comment lists every variable and why.

## Supported languages

The resolver parses package-manager metadata for the established monorepo lanes,
including:

- **Python**: `pyproject.toml` (`coding-adventures-*` prefix)
- **Ruby**: `.gemspec` (`coding_adventures_*` prefix)
- **Go**: `go.mod` (full module paths)
- **TypeScript**: `package.json` (`@coding-adventures/*` scoped names)
- **Rust**: `Cargo.toml` (crate names with path dependencies)
- **Elixir**: `mix.exs` (`coding_adventures_*` atom names)
- **Lua**: `.rockspec` files (`coding-adventures-*` rock names)
- **Perl**: `Makefile.PL` / `cpanfile` package references
- **Haskell**: Cabal package dependencies
- **.NET**: C# and F# project references

Rust resolution reads path entries from every Cargo table that is compiled
into the crate: `[dependencies]`, `[build-dependencies]` (and the legacy
`build_dependencies`), and the same tables under `[target.<cfg>.…]` for any
cfg, quoted or a bare triple, as a union over all targets. Entries count both
as inline tables (`name = { path = "..." }`, whose arrays may continue onto
later lines) and as `[dependencies.name]` sub-tables with a `path = "..."`
key. A `package = "..."` rename is authoritative. Crate names are
ASCII-lowercased and matched against each Rust package's directory name and
declared `[package]` `name`. Dev-dependencies in every form, `[patch]`,
`[replace]`, `[workspace]`, package metadata, features, comments, and
registry-only dependencies never create edges. Field and sub-table keys may
be bare or quoted (`"path" = "..."`), continuation lines are joined in linear
time, and a crate that resolves itself is a `DEPENDENCY_SELF_EDGE` error (exit
status 2). The line procedure is the Rust
paragraph of `code/specs/build-tool-conformance.md`; the shared
`resolution/rust-field-aware` fixture pins it, and the reader returns the same
dependency names as the Go reference reader for all 1,650 tracked
`Cargo.toml` files (checked 2026-11-02).

Lua rockspecs are decoded as strict UTF-8. Malformed metadata fails closed with
the stable `METADATA_INVALID_UTF8` diagnostic and CLI exit code 2; a valid
literal U+FFFD replacement character remains valid UTF-8.

Emitted build plans use repository-relative forward-slash package paths on
every platform, including Windows, so downstream jobs receive the same logical
plan regardless of the producer host.

Git-diff package matching uses the same repository-relative forward-slash
paths on every platform. Its integration tests create native temporary Git
repositories and invoke Git with direct argument vectors, so the package suite
runs without a POSIX shell on Windows.

## Portable bounded glob matching

Declared source patterns compile into immutable Unicode-scalar tokens before
the hasher walks a package or Git-diff selection examines a changed file. A
whole double-star segment crosses path components; `*` and `?` stay within one
component; and character classes retain Python `fnmatchcase` literals,
leading-`!` negation, ascending ranges, literal edge hyphens, and literal
leading closing brackets. Unmatched opening brackets and braces remain
literal. Descending ranges and the ambiguous operators `--`, `&&`, `~~`, and
`||` raise the stable typed `GlobPatternError`.

Both the path and segment matchers use rolling-row dynamic programs. Their
test-only state evidence pins the exact rectangular state bound, while a
reverse closing-bracket index keeps parser work linear even for long unmatched
bracket runs. Complete declared lists are compiled before candidate
enumeration, so an invalid later pattern cannot hide behind an earlier match,
an empty filesystem, an empty Git diff, or the always-relevant BUILD shortcut.

## Process-free graph and diff selection

`evaluateGraph()` and `evaluateDiffSelection()` form a pure production seam
under the checkout-coupled resolver and Git adapter. They consume only
caller-owned values and dynamically satisfy the exact eight graph and twelve
diff-selection neutral cases. The operations provide canonical edges and
prerequisite-first levels, deterministic dependent and prerequisite closure,
exact BUILD-front handling, portable strict globs, shared repository-input
fanout, and stable all-or-error results.

Diff selection validates the complete request before selection. Every declared
pattern/path pair is conservatively charged by Unicode-scalar length against
one 50,000,000-unit operation ceiling before the matcher runs. Repository
boundary data is supplied as inert decoded data with its domain-separated
digest; the evaluator bounds depth, nodes, containers, and aggregate string
bytes and rejects cycles or shared containers before canonical encoding. Root
identity uses the pinned Unicode 17 NFC and full-casefold tables, so aliases or
ancestor overlaps fail independently of host locale and punctuation order.

Neither API locates fixtures, reads files, invokes Git, launches processes,
inspects environment variables, accesses credentials or the network, consults
time, or uses randomness. Fixture discovery and JSON decoding remain solely in
the native test suite.

## Process-free orphan-crate validation

`validateOrphanCrateSnapshot()` consumes a closed, caller-supplied snapshot of
Cargo-manifest directories, recognized BUILD records, and exemption-ledger
entries. It derives direct and ancestor BUILD coverage, ignores only exact
generated-artifact components, reports empty or unlisted crates, rejects
malformed exemptions with a fixed redacted ledger path, detects stale
exemptions, and returns the active `PENDING` count.

The adapter uses the shared fixed BUILD filename order, Unicode-scalar path
limits and ordering, Python-compatible reason whitespace and diagnostic-detail
ordering, and the source-pinned Unicode 17 NFC plus full-casefold tables for
duplicate exemption identities. It does not enumerate the checkout, inspect
the filesystem, consult Git, launch a process, read the environment, or access
the network. All four language-neutral orphan-crate fixtures enter through this
TypeScript-native API.

## Process-free tracked-artifact validation

`validateTrackedArtifactSnapshot()` consumes bounded path records supplied by a
reviewed caller. It rejects unsafe portable paths with redacted diagnostics and
detects exact, nested, case, and Unicode compatibility aliases of
`node_modules`. Backslashes are normalized lexically; diagnostic ordering uses
Unicode scalar values rather than UTF-16 code units or the host locale.

The adapter is deliberately not a repository scanner. It does not enumerate a
checkout, invoke Git, open paths, follow symlinks or reparse points, inspect the
environment, start a process, or use the network. NFC, NFKC, full default case
folding, and full uppercase come from the generated Unicode 17.0.0 module, not
Node's ambient ICU tables. Regenerate and verify that module from the repository
root with:

```bash
(cd code/programs/typescript/build-tool && npm ci)
python code/scripts/generate_tracked_artifact_unicode17.py
python code/scripts/generate_tracked_artifact_unicode17.py --check
```

Generation executes both the Python and TypeScript outputs against the pinned
official normalization, case-folding, and uppercase vectors before accepting
either artifact.

## Process-free extra-CI toolchain declarations

`evaluateToolchainSnapshot()` consumes only caller-owned package names,
languages, and the five closed platform BUILD fronts. The package-local test
suite dynamically discovers every language-neutral
`toolchain-detection-*.json` fixture and evaluates it through this native
boundary. The API applies explicit darwin/Linux/Windows front precedence and
returns a fresh frozen boolean map over the sorted 16-toolchain registry.

The boundary meters UTF-8 bytes and LF-delimited logical lines before parsing,
rejects aggregate snapshots immediately when their ceiling is crossed, and
recognizes only exact bounded `# needs-toolchain: NAME` comments. Direct
callers receive stable typed shape and resource errors for sparse, duplicate,
oversized, or out-of-grammar snapshots. The evaluator does not enumerate the
checkout, read files, invoke Git, inspect the environment, start a process, or
access the network.

## Platform-specific BUILD files

The discovery system supports platform-specific BUILD files with the following priority:

| Platform        | Priority                                        |
| --------------- | ----------------------------------------------- |
| macOS (darwin)  | `BUILD_mac` > `BUILD_mac_and_linux` > `BUILD`   |
| Linux           | `BUILD_linux` > `BUILD_mac_and_linux` > `BUILD` |
| Windows (win32) | `BUILD_windows` > `BUILD`                       |

## Usage

```bash
# Auto-detect repo root, build changed packages
npx tsx src/index.ts

# Specify root explicitly
npx tsx src/index.ts --root /path/to/repo

# Rebuild everything
npx tsx src/index.ts --force

# Show what would build without building
npx tsx src/index.ts --dry-run

# Limit parallel workers
npx tsx src/index.ts --jobs 4

# Only build Python packages
npx tsx src/index.ts --language python
```

## Development

```bash
# Install pinned development dependencies
npm ci

# Typecheck production and adapter source without emitting generated files
npm run typecheck

# Run tests (test-bootstrap on Node's test runner)
npm test

# Run tests with the coverage gate
npm run test:coverage
```

The generic `BUILD` front builds `test-bootstrap`, installs dependencies, runs
this strict no-emit compiler gate, and then the coverage suite, in that order.
Tests stay outside the production `tsconfig.json`; every adapter added under
`src/` is covered automatically without introducing a second test-only compiler
contract.

Tests need `test-bootstrap` built first (the `BUILD` file does it) and Node
22.15 or newer: `tests/resolve-ts.mjs` uses `registerHooks` to map the sources'
`./x.js` imports onto the `.ts` files. Coverage is gated at 80% of lines,
branches and functions over `src/`, except the `index.ts` entry point. Node
reports only loaded files, so `tests/build-front.test.ts` loads every module.

A test that starts a child process running `src/*.ts` through `tsx` must pass
`NODE_V8_COVERAGE: ""` in the child's environment. `tsx` compiles to different
offsets, and merging its report with the parent's corrupts the figures.

## Design decisions

- **Zero runtime dependencies**: Only uses Node.js built-in modules (`node:fs`, `node:path`, `node:crypto`, `node:child_process`, `node:os`, `node:util`).
- **Pinned Unicode policy**: The tracked-artifact validator embeds reviewed
  Unicode 17.0.0 data under Unicode License v3; distributions include
  `UNICODE-LICENSE.txt`, and package metadata declares
  `MIT AND Unicode-3.0`.
- **Portable metadata diagnostics**: Strict-decoding failures use repository-relative paths and never expose checkout-specific host paths.
- **Collision-safe discovery**: Canonical package/program identities are unique;
  duplicate diagnostics contain sorted repository-relative paths and never
  expose the checkout root.
- **Inline directed graph**: Rather than importing an external graph library, the resolver includes a minimal DirectedGraph implementation.
- **ESM-only**: Uses ES modules throughout (`"type": "module"` in package.json).
- **Literate programming**: All source files include extensive comments explaining concepts, algorithms, and design decisions.

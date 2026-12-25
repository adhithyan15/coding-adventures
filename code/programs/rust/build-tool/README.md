# Build Tool (Rust)

A **Rust port** of the Go build tool for the coding-adventures monorepo. It discovers packages, resolves dependencies, hashes source files for change detection, and rebuilds only what changed. Independent packages are built in parallel using Rayon's work-stealing thread pool.

## What it does

This tool discovers packages in the monorepo via recursive `BUILD` file walking,
resolves inter-package dependencies, hashes source files for change detection,
and only rebuilds packages whose source or dependency inputs changed.
Independent packages are built in parallel. Discovery uses the repository's
canonical language registry, skips exact case-sensitive generated artifact
components such as Cabal `dist-newstyle` and Dune `_build`, preserves similarly
named source directories such as `_Build` and `_build-example`, and retains a
`programs` identity segment so a library and program with the same basename
stay distinct.

Source hashing independently applies the complete language-neutral
27-component generated-directory registry before extension or declared-source
matching, including exact lowercase `blib` while retaining `Blib` and
`blib-example`, and does not cross POSIX directory links or Windows
junction/reparse points. Text metadata is decoded deterministically: Lua
`.rockspec` files must be strict UTF-8, and invalid bytes fail closed instead of
silently deleting dependency edges.

When callers supply declared source globs, their matching is host-independent.
The matcher compiles the complete pattern list before walking candidates,
counts `?`, classes, and
ranges in Unicode scalars, recognizes `**` only as a whole path segment, and
uses bounded rolling-row dynamic programs instead of recursive suffix trials.
Portable classes retain leading-`!` negation, ascending ranges, literal leading
`]`, and literal edge-position `-`. Descending ranges and the ambiguous `--`,
`&&`, `~~`, and `||` operators return one typed stable error before matching.
Unmatched `[` remains literal, and no host glob, regular-expression, process,
environment, or network authority enters the decision.
The compatibility `match_path` helper converts invalid syntax to a non-match
without panicking; BUILD-file hosts use the typed API and complete-list
preflight above so invalid input remains distinguishable from a non-match.

The reusable `graph_diff` core accepts only caller-supplied values. It
canonicalizes graph edges and prerequisite-first levels, performs exact
package and shared-repository-input selection, and returns either one complete
result or one stable error code. Its Cargo test-trigger operation starts from
inert package, graph, relation, and changed-package lists: it closes ordinary
dependents, follows trigger relations exactly one hop, and only then closes
ordinary prerequisites. Trigger relations never become graph edges, so valid
dev-dependency cycles cannot poison build ordering. Strict-glob work is
preflighted across the whole operation with the neutral 50,000,000
Unicode-scalar ceiling before the first match, while first-seen glob
declarations are charged by exact UTF-8 bytes against a separate 4 MiB ceiling
before normalization. Repository-boundary inputs are depth, node, container,
and string bounded; their versioned canonical SHA-256 and schema are verified
before request-dependent path-classification preflights. The core never reads a
checkout or acquires process, environment, clock, randomness, or network
authority.

The Cargo trigger snapshot resolver is the authority-free bridge between the
strict neutral manifest records and that one-hop selector. Callers provide
immutable package roots, crate directories, development/root-patch paths,
normal/build link paths, Cargo-configuration redirect evidence, and exact
orphan exemptions. The resolver performs byte-exact lexical path reduction,
attributes nested crates to the deepest containing package, follows link
closure through exempt orphan crates, memoizes shared diamonds in compact
interned bitsets, indexes ownership by path segment, removes self-relations,
and returns at most 16,384 sorted unique trigger pairs. Duplicate identities,
missing or unowned crates, redirects, cycles, unsafe paths, and a dependency
chain beyond 16 crate records fail atomically with stable codes. It never opens
a manifest or ledger, resolves a host path or symlink, inspects environment
state, runs a process, or accesses the network; those operations belong to the
separate native adapter.

Diff validation retains only compact per-package glob work factors. After the
whole-operation preflight succeeds, one validated pattern is compiled at a
time and reused across that package's indexed candidate paths. Package roots
use segment-ordered collision validation, changed paths use an allocation-free
ancestor index with an explicit 50,000,000-unit prefix-work ceiling instead of
a package-by-path cross product, and shared boundary rules expand only for
changed input paths. Relevant descendant-boundary rules apply the same explicit
ceiling to package-root prefix classification. This keeps zero-path and
max-shape inert snapshots from materializing unused token trees or
input-consumer products.

## Building

```bash
cd code/programs/rust/build-tool
cargo build --release
```

The release binary is at `target/release/build-tool` (or `build-tool.exe` on Windows).

## Usage

```bash
# Auto-detect repo root, build all changed packages
./build-tool

# Specify root explicitly
./build-tool --root /path/to/repo

# Rebuild everything regardless of cache
./build-tool --force

# Show what would build without actually building
./build-tool --dry-run

# Limit parallel workers
./build-tool --jobs 4

# Only build Python packages
./build-tool --language python

# Custom cache file location
./build-tool --cache-file /tmp/my-cache.json

# Custom git diff base
./build-tool --diff-base origin/develop
```

## CLI flags

| Flag | Default | Description |
|------|---------|-------------|
| `--root` | auto-detect | Repo root directory (walks up looking for .git) |
| `--diff-base` | origin/main | Git ref to diff against for change detection |
| `--force` | false | Rebuild everything regardless of cache |
| `--dry-run` | false | Show what would build without executing |
| `--jobs` | CPU count | Maximum parallel build jobs |
| `--language` | all | Filter to one canonical discovery language or use `all` |
| `--cache-file` | .build-cache.json | Path to the build cache file |

## Architecture

The tool is organized into focused modules, each responsible for one aspect of the build pipeline:

1. **graph** — Directed graph data structure with topological sort and affected-node queries
2. **discovery** — Recursively walks for `BUILD` files to find packages
3. **resolver** — Parses supported package metadata, including strict UTF-8 Lua rockspecs and Cargo link tables, into dependency edges
4. **hasher** — SHA256 hashing for change detection
5. **cache** — JSON-based build cache (read/write with atomic saves)
6. **executor** — Parallel execution with Rayon thread pool
7. **gitdiff** — Git-based change detection (default mode), through **gitexec**
8. **reporter** — Terminal-friendly build report formatting
9. **validator** — Pure build-contract, orphan-crate, and tracked-artifact validation
10. **toolchain_detection** — Pure bounded snapshot evaluation for extra CI toolchain declarations
11. **graph_diff** — Pure bounded graph and diff-selection evaluation for inert snapshots

Tracked-artifact snapshots explicitly require Unicode 17.0.0. The validator's
exactly pinned `oxixml-unicode` tables cover NFC, NFKC, full default folding,
and root full uppercase without inheriting host-runtime Unicode data.

## Hardened git

Change detection reads the repository under test, and that repository's
own `.git/config`, attributes and info files are input the build tool does
not trust. Every git command goes through `src/gitexec.rs`. It finds `git` in
absolute `PATH` entries only, resolves it through symlinks, and refuses one the
repository holds or chose (including part-way through a symlink chain). Git's
environment is built from nothing, so a caller's `GIT_DIR`, `GIT_WORK_TREE` or
`GIT_INDEX_FILE` cannot redirect a pass. With no trustworthy git, the run builds
more. The module's comment lists every variable and why.


- `run_git` runs only `rev-parse` and `merge-base`, which read refs and
  objects and never the working tree.
- `diff_commits` resolves both sides to commit ids, takes the merge base
  itself, and diffs two trees, with options from a short allowlist.
- Both pass fixed global arguments and environment overrides that switch
  off every program git could be told to run (external diff, textconv,
  fsmonitor, hooks, credential helpers, lazy fetches) and every setting
  that changes what a diff says (color, binary attributes, relative paths,
  inter-hunk context, grafts, replace refs).
- Each git call has a timeout. When the `ci.yml` patch cannot be read for
  any reason, the build tool rebuilds everything with every toolchain.

```rust
// Files changed between the merge base of origin/main and HEAD.
let result = gitexec::diff_commits(
    repo_root, "origin/main", "HEAD",
    &["--no-renames", "--name-only", "-z"],
    &[], true, Duration::from_secs(30),
);
```

## Rayon parallelism

The Rust implementation uses Rayon's work-stealing thread pool instead of Go's goroutine model. Rayon automatically distributes work across OS threads. For each dependency level, we use `par_iter()` to execute builds in parallel:

```rust
pool.install(|| {
    to_build.par_iter().for_each(|pkg| {
        let result = run_package_build(pkg);
        // Update cache and results...
    });
});
```

This is equivalent to the Go implementation's goroutine + semaphore pattern, but more idiomatic for Rust.

## Comparison with Go implementation

| Feature | Go (primary) | Rust (this) |
|---------|-------------|-------------|
| Startup time | ~5ms | ~3ms |
| Concurrency | goroutines | Rayon thread pool |
| Dependencies | none (static binary) | none (static binary) |
| Safety | runtime checks | compile-time guarantees |
| Memory | GC-managed | ownership-based, no GC |

## Running tests

```bash
cargo test -- --nocapture
```

The glob suite additionally pins astral and decomposed Unicode behavior,
strict character classes, literal unmatched brackets, whole-segment globstars,
adversarial path and segment state grids, and complete declared-list preflight.
Parser and matcher regression counters prove linear bracket parsing and one
visit per dynamic-programming state rather than relying on timing thresholds.

The native suite discovers and consumes every language-neutral
`toolchain-detection-*.json` fixture. Direct boundary tests also cover the
per-front and aggregate resource ceilings, empty platform-front precedence,
exact CRLF parsing, null-versus-empty schedules, aliases, forced toolchains,
error precedence, and fresh deterministic result maps without reading the
filesystem or invoking Git, processes, environment variables, or the network.

Graph/diff conformance tests dynamically enumerate and pin the exact eight
`graph-*.json` and twelve `diff-selection-*.json` neutral cases, including the
shared-input multi-consumer reverse index, deterministic transitive closures,
strict character classes, unknown-path policies, repository-boundary digest,
and the exact-at/over 50,000,000 match-work boundary.
The Cargo test-trigger suite separately pins all six
`test-trigger-selection-*.json` cases. The same successful cases are evaluated
through Go's established one-hop selection helpers, while Rust additionally
pins fail-closed graph/relation diagnostics and exact cardinality ceilings.
The Cargo trigger snapshot suite separately covers package-root, nested-crate,
and exempt-orphan attribution; transitive root-patch closure; deterministic
shared diamonds; self-edge removal; exact 16/17-depth behavior even when a
shallower cached closure exists; redirect, missing, unowned, unsafe, duplicate,
cycle, and amplified-relation refusal; exact at/over output limits; and
input-order-independent output.

## Discovery and metadata diagnostics

Discovery rejects any residual qualified-name collision before dependency
resolution. The diagnostic contains the shared identity and sorted
repository-relative paths without exposing the checkout root:

```text
DUPLICATE_PACKAGE_IDENTITY: package=unknown/demo paths=code/packages/alpha/demo,code/packages/beta/demo
```

The shared `discovery/language-registry` fixture covers the canonical buckets
that were previously omitted, while `discovery/duplicate-identity` verifies
the stable CLI exit-code-2 failure path.

Lua `.rockspec` metadata is decoded as strict UTF-8 before dependency parsing.
Invalid bytes stop resolution, return exit code `2`, and emit a stable diagnostic
without the checkout root:

```text
METADATA_INVALID_UTF8: package=lua/pkg manifest=code/packages/lua/pkg/coding-adventures-pkg-0.1.0-1.rockspec encoding=UTF-8
```

The resolver and real CLI tests materialize the language-neutral
`resolution/lua-utf8` and `resolution/lua-invalid-utf8` fixtures.

Rust resolution reads path entries from every Cargo table that is compiled
into the crate: `[dependencies]`, `[build-dependencies]` (and the legacy
`build_dependencies`), and the same tables under `[target.<cfg>.…]` for any
cfg, quoted or a bare triple, as a union over all targets. Entries count both
as inline tables (`name = { path = "..." }`, whose arrays may continue onto
later lines) and as `[dependencies.name]` sub-tables with a `path = "..."`
key. A `package = "..."` rename is authoritative, field and sub-table keys
may be bare or quoted (`"path" = "..."`), and continuation lines are joined
in linear time. The crate name is matched,
ASCII-lowercased, against each Rust package's directory name and declared
`[package]` `name` (a WASM wrapper only by its declared name). Dev-dependencies
in every form, `[patch]`, `[replace]`, `[workspace]`, package metadata,
features, comments, and registry-only dependencies never create edges. The
reader is the line procedure of the Rust paragraph of
`code/specs/build-tool-conformance.md`, not the `toml` crate, so it draws the
same edges as every other front; the shared `resolution/rust-field-aware`
fixture pins it, and it returns the same dependency names as the Go reference
reader for all 1,650 tracked `Cargo.toml` files (checked 2026-11-01).

Orphan-crate validation also consumes only caller-supplied inert records. It
models source directories, Cargo manifests, recognized BUILD files, and the
reviewed exemption ledger without reading the checkout. Runnable BUILD files
cover their own directory and descendants through `code/`; a nearer empty BUILD
does not mask runnable ancestor coverage, while uncovered manifests report the
closest empty BUILD using the contract's fixed filename order. Exemptions fail
closed on unsafe, outside-scan, artifact, duplicate, unknown-kind, or blank-
reason entries, redact hostile paths to `code/BUILD-EXEMPTIONS`, and report
covered or removed entries as stale. Its tests consume all four shared
`validation/orphan-*` conformance fixtures and adversarial Unicode/path cases.
Canonical diagnostic detail keys use the neutral oracle's Python-compatible
ASCII JSON escaping so Unicode values retain identical cross-runtime ordering.

Tracked-artifact validation consumes caller-supplied inert records only. It
slash-normalizes portable paths, rejects unsafe paths at the fixed redacted
path `repository`, and identifies `node_modules` components with full Unicode
NFKC case folding. Normalization, folding, and reserved-name uppercasing all use
one exactly pinned Unicode 17.0.0 table snapshot. Regular files, symlinks, and
reparse points follow the same policy; the validator does not inspect Git, the
filesystem, processes, the environment, or the network. Its tests consume all five shared
`validation/tracked-artifacts-*` conformance fixtures, including Unicode scalar
length and ordering boundaries.

A resolved dependency self-edge also fails closed with exit code `2` instead
of reaching the embedded graph assertion:

```text
DEPENDENCY_SELF_EDGE: package=elixir/pkg manifest=code/packages/elixir/pkg/mix.exs dependency=elixir/pkg
```

The shared `resolution/elixir-program-package` fixture verifies that the
`grammar_tools` package and program remain distinct, while
`resolution/elixir-self-edge` verifies the stable error path.

## How it fits in the stack

This is a **program** (not a library). It embeds a directed graph implementation directly rather than importing one as a separate crate, keeping the tool self-contained. The graph module implements the same algorithms as the Go `directed-graph` package.

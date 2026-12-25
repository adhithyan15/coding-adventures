# coding-adventures-build-tool

An incremental, parallel monorepo build tool with hash-based caching.

## What it does

This CLI program:
1. Discovers all packages via recursive `BUILD` file walking
2. Resolves dependencies from each supported ecosystem's package metadata
3. Builds a directed graph of dependencies
4. Hashes all source files in each package
5. Compares hashes against a committed cache file (.build-cache.json)
6. Only runs BUILD commands for packages whose hash (or dependency hash) changed
7. Runs independent packages in parallel using concurrent.futures

Discovery follows the shared canonical language registry. It classifies the
emerging OCaml package and program buckets, prunes Dune's exact case-sensitive
`_build` output component before testing BUILD membership, and preserves
similarly named source components such as `_Build` and `_build-example`.
OCaml remains outside the established-lane completion denominator until its
separate promotion gates pass.

Source hashing prunes the shared complete registry of generated, dependency,
VCS, cache, and temporary directory components before either extension or
declared-source matching. Component names are exact and case-sensitive, so
`_build`, `blib`, and `dist-newstyle` are excluded while `_Build`, `Blib`,
`blib-example`, `_build-example`, `Dist-newstyle`, and
`dist-newstyle-example` remain eligible source paths.
Directory and file symlinks plus Windows junction/reparse attributes are
excluded before source matching or file reads.

The Python wheel carries a byte-for-byte snapshot of the checked
`build-tool-v1/language-source-input-registry.json` contract. Its production
collector uses the complete 23-language registry: recursive suffixes and
exact names, root-only names and variable manifests, language-wide exact
paths, exact package inputs, and bounded native-companion/resource scopes.
Universal BUILD fronts are recursive; `required_capabilities.json` is root-
only. Fixed paths apply even with declared source globs, while recursive and
scoped inputs are replaced by those globs in declared mode. The two reviewed
site roots use the TypeScript registry despite their legacy `unknown/*` graph
names; other unknown languages and unregistered site roots fail closed. This
package-local step does not yet hash the separately registered shared ancestor
or generated-pruning-exception inputs. To refresh the installed projection
after a reviewed neutral registry edit, run
`python tools/sync_source_input_registry.py` from this package; CI checks
`--check` and the full neutral case roster.
Collection bounds candidate and selected counts, glob matching work, and
individual and aggregate source bytes before hashing; unsafe or ambiguous
portable path spellings, linked roots, hardlinked inputs, and non-regular files
fail closed.

Declared-source globs are matched by a pure, host-independent engine. An
entire `**` path segment spans zero or more segments; `*`, `?`, and portable
character classes operate on Unicode scalar values within one segment. Both
levels use iterative dynamic programming, which bounds adversarial near-miss
work by their state grids. Character classes preserve leading `!` negation,
ascending ranges, literal bracket/hyphen edge cases, and unmatched `[` while
rejecting descending ranges and ambiguous `--`, `&&`, `~~`, or `||`
operators before matching. Diff selection and source hashing validate the
complete declared-glob list before visiting candidates, preventing an earlier
match or an empty candidate set from hiding an invalid later pattern. Closing
bracket positions are indexed once, so unmatched literal `[` runs remain
linear-time to validate.

`build_tool.graph_diff` is the process-free native graph and diff-selection
boundary. It consumes immutable caller-materialized records, emits canonical
dependency edges and deterministic prerequisite-first levels, and derives
changed, dependent-closed affected, and prerequisite-only package sets. Strict
source selection recognizes only the five exact recursive BUILD fronts and the
portable matcher above; known near-BUILD paths remain unselected. Optional
repository-source boundaries are digest-pinned and exact-path matched. Before
the first glob match, the operation charges the complete applicable
pattern/path cross product against a fixed 50,000,000 Unicode-scalar work
ceiling, while exact BUILD fronts cost zero. The core reads no checkout, Git
state, environment, credentials, clock, process, or network resource. Its
package-local tests dynamically pin and consume every one of the eight graph
and twelve diff-selection language-neutral cases.

`build_tool.ci_gate_selection` is a separate process-free CI decision boundary.
It accepts a caller-supplied in-memory registry, nullable affected-package and
changed-file snapshots, and a force flag. Every gate receives a sorted,
deterministic `run_` verdict; unavailable snapshots and changes to the fixed
gating-machinery sentinels run all gates. Before calling the portable glob
matcher, the operation validates every registry entry and preflights the
complete deduplicated pattern/file cross product against a 50,000,000-unit
Unicode-scalar work ceiling. Exceeding it returns only
`CI_GATE_MATCH_LIMIT_EXCEEDED`, never partial gate outputs. Package-local tests
replay every checked-in language-neutral CI-gate selection case. File loading, Git,
workflow outputs, and an execution adapter remain outside this pure function.

The source registry includes OCaml `.ml`, `.mli`, and `.opam` inputs plus the
exact `.ocamlformat`, `dune`, and `dune-project` metadata names in extension
and declared-source modes; applicable `.opam` manifests remain inputs even
when declared source globs omit them. Package digests sort normalized
repository-relative paths, encode each path as UTF-8 with an explicit byte-
length frame, then append an unsigned 64-bit content length and the file's
exact raw bytes. A same-content rename therefore invalidates the cache without
leaking an absolute checkout path, host metadata, or locale-dependent decoding
into the digest. POSIX opens every lexical directory component and the leaf
with no-follow semantics. Windows retains non-delete-sharing handles for every
directory component, rejects reparse attributes including at the package root,
then requires the opened leaf's final path to equal its lexical source path.
The file descriptor's identity and mutation signature are checked before and
after streaming on both platforms.

Dependency digests use the same hashing-v1 frame: transitive dependencies are
sorted by package identity, then each UTF-8 identity and decoded 32-byte
SHA-256 digest is preceded by its unsigned 64-bit byte length. The cache's
combined identity is SHA-256 over the raw 32-byte package digest followed by
the raw 32-byte dependency digest. Missing or noncanonical dependency digests
fail closed instead of silently creating an incomplete cache identity. The
native cache file continues to retain package and dependency hashes separately;
comparing both fields is equivalent for local invalidation and avoids a cache-
format migration. Both normal and plan-file execution compute all package
digests before dependency digests, keeping fail-closed validation independent
of lexical discovery order.

## Fixed-point repository input selection

The process-free diff selector consumes the canonical repository source boundary. It routes the fixed-point Warrant model and Q16.16 cases file to `rust/fixed-point`; the exact root and Rust-workspace Cargo configuration, manifest, and lockfile also select existing Rust Cargo consumers. The scope is package-specific, and nearby fixture versions, backups, and unregistered paths do not inherit the relation. Python's package source hasher remains package-local; this boundary is used for change selection, not as a claim that Python hashes Rust inputs.

## Usage

```bash
# Auto-detect root, build changed packages
build-tool

# Specify root explicitly
build-tool --root /path/to/repo

# Rebuild everything
build-tool --force

# Show what would build without building
build-tool --dry-run

# Limit parallel workers
build-tool --jobs 4

# Only build Python packages
build-tool --language python

# Safely plan the field-aware Haskell and JVM lanes
build-tool --language haskell --dry-run
build-tool --language java --dry-run
build-tool --language kotlin --dry-run

# Safely plan the field-aware .NET lanes
build-tool --language csharp --dry-run
build-tool --language fsharp --dry-run

# Safely plan the field-aware Dart lane
build-tool --language dart --dry-run

# Re-emitting to the same path atomically replaces the prior complete plan
build-tool --emit-plan build-plan.json
build-tool --emit-plan build-plan.json
```

## How it fits in the stack

This is a standalone program (not a library) that orchestrates builds across
the entire coding-adventures monorepo. It understands the recursive `BUILD`
discovery convention used throughout the repository and orchestrates every
language listed by `build-tool --help`.

Discovery infers a language only from an exact `packages/<language>` or
`programs/<language>` bucket. Package identities use `<language>/<name>`;
program identities preserve their role as `<language>/programs/<name>`, so a
package and program with the same basename never collide. Haskell, Java,
Kotlin, C#, F#, and Dart are available as explicit filters because their
manifest resolvers are field-aware. C# and F# both request the shared `dotnet`
CI toolchain; Dart requests the `dart` toolchain.

Lua rockspec metadata is decoded as strict UTF-8. Invalid text fails closed with
the stable `METADATA_INVALID_UTF8` diagnostic rather than using a host locale or
silently replacing bytes.

Tracked-artifact validation is likewise runtime-neutral. Its closed snapshot
names Unicode 17.0.0, and NFC, NFKC, full default folding, and root full
uppercase use generated source-embedded tables from hash-pinned Unicode
Consortium inputs. Validation does not read Unicode data from the filesystem,
launch a process, inspect the environment, or access the network.
The package remains MIT-licensed code with its derived Unicode tables under
Unicode License v3 (`Unicode-3.0`); every wheel and source distribution ships
the full `UNICODE-LICENSE.txt` notice.

Ordinary dependency aliases are resolved only inside the package's ecosystem.
For example, the same `coding-adventures-shared` name in Lua, Perl, Python, and
Haskell maps to four distinct package identities. A legacy BUILD file may name
an intentional cross-language dependency only with its exact qualified identity:

```text
# build-tool: deps=lua/shared
```

Unknown, unqualified, and self-referential comment entries are ignored. Library
packages retain priority over same-named programs within one ecosystem.

Haskell resolution accepts exactly one root Cabal manifest and reads only its
`build-depends` fields. Plain directory names, the legacy
`coding-adventures-` form, and the declared Cabal package name are aliases in
the Haskell scope. Java and Kotlin resolution scans real multiline
`includeBuild("...")` calls outside nested comments and example strings, then
normalizes their relative paths lexically against already discovered roots in
the same language. Referenced targets are never opened or followed.

C# and F# resolution scans only `.csproj` and `.fsproj` files directly inside
each discovered root. It accepts literal quoted `Include` attributes from
unqualified `ProjectReference` start elements, normalizes `/` and `\` paths
lexically, and matches exact project files already discovered in the shared
C#/F#/dotnet scope. It does not evaluate XML entities, MSBuild properties,
conditions, wildcards, package references, or nested test projects, and it
never opens or follows a referenced target.

Dart resolution reads only the root `pubspec.yaml` in each discovered package
or program. It accepts direct mapping keys under the root `dependencies` and
`dev_dependencies` sections, including dependencies whose scalar value is a
nested source map, but never treats nested `path`, `git`, `url`, `ref`, or
`sdk` keys as dependencies. Directory snake-case names, the legacy
`coding_adventures_` prefix, and an exact unquoted root `name` field are aliases
inside the Dart scope. A declared name that collides with another
same-priority Dart package makes that alias ambiguous and therefore inert.
Other root fields, comments, lockfiles, unknown names, and self references are
ignored, and referenced paths are never opened or followed.

Rust resolution reads path entries from every Cargo table that is compiled
into the crate: `[dependencies]`, `[build-dependencies]` (and the legacy
`build_dependencies`), and the same tables under `[target.<cfg>.…]` for any
cfg, quoted or a bare triple, as a union over all targets. Entries count both
as inline tables (`name = { path = "..." }`, whose arrays may continue onto
later lines) and as `[dependencies.name]` sub-tables with a `path = "..."`
key. A `package = "..."` rename is authoritative. The crate name is matched,
ASCII-lowercased, against each Rust package's directory name and declared
`[package]` `name`. Dev-dependencies in every form, `[patch]`, `[replace]`,
`[workspace]`, package metadata, features, comments, and registry-only
dependencies never create edges. Field and sub-table keys may be bare or
quoted (`"path" = "..."`), continuation lines are joined in linear time, and a
crate that resolves itself is a `DEPENDENCY_SELF_EDGE` error (exit status 2).
The line procedure is the Rust paragraph of
`code/specs/build-tool-conformance.md`; the shared
`resolution/rust-field-aware` fixture pins it, and the reader returns the same
dependency names as the Go reference reader for all 1,650 tracked
`Cargo.toml` files (checked 2026-11-02).

Plan emission writes a complete JSON document to an exclusively created,
writer-owned sibling temporary file and publishes it with the platform's
replace-if-present primitive. Reusing an existing `--emit-plan` destination is
therefore supported on Windows, macOS, and Linux without following a
predictable staging path. If staging or replacement fails, the previously
published plan remains intact and the writer makes a best-effort cleanup of its
temporary file.

`build_tool.toolchain_detection.evaluate_snapshot` is the process-free native
boundary for extra CI toolchain declarations. It accepts only caller-supplied
platform, package, BUILD-front, selection, and forced-toolchain data; applies
platform-front precedence without falling through an explicitly empty front;
and returns a fresh complete 16-key boolean map or one stable unsupported
diagnostic. Its package-local pytest suite discovers and consumes all 11
language-neutral `toolchain-detection-*.json` fixtures and directly exercises
the exact encoded UTF-8 byte, logical-line, aggregate, CRLF, caller-mutation,
and scheduling boundaries. The module does not inspect the checkout, Git,
installed programs, the environment, credentials, or the network, and it does
not launch processes.

The process-free tracked-artifact validator consumes the shared closed snapshot
as inert ordinal, path, and entry-kind records. It normalizes separators,
rejects unsafe paths at the fixed redacted `repository` location, and rejects
exact, nested, case, and Unicode compatibility aliases of a `node_modules`
component. Regular, symlink, and reparse metadata is classified identically;
path limits and diagnostic ordering use Unicode scalar values, and Windows
reserved basenames use full Unicode uppercase mapping before comparison;
trailing slash and backslash separators are rejected as empty components. The
validator never enumerates Git, opens or follows a path, launches a
process, reads the environment, or accesses the network.

The process-free orphan-crate validator likewise accepts only a closed snapshot
of normalized Cargo-manifest directories, recognized BUILD paths and states,
and raw exemption-ledger records. It derives runnable ancestor coverage, empty
BUILD diagnostics, invalid and stale exemptions, and the active `PENDING`
count with stable language-neutral ordering. Artifact components are excluded
by exact case-sensitive name; exemption aliases use the package's pinned
Unicode 17 NFC and full-casefold tables, while suppression and stale checks use
exact portable paths. Unsafe exemption paths are redacted to
`code/BUILD-EXEMPTIONS`. The adapter does not enumerate the checkout, parse a
live manifest or ledger, consult Git, launch a process, read the environment,
or access the network.

## Which git, and with what environment

Every git command goes through `build_tool/gitexec.py`. It finds `git` in absolute `PATH`
entries only, resolves it through symlinks, and refuses one the repository
holds or chose (including part-way through a symlink chain). Git's environment
is built from nothing, so a caller's `GIT_DIR`, `GIT_WORK_TREE` or
`GIT_INDEX_FILE` cannot redirect a pass. With no trustworthy git, the run
builds more. The module's comment lists every variable and why.

## Installation

```bash
cd code/programs/python/build-tool
uv pip install -e ".[dev]"
```

## Development

```bash
uv run pytest tests/ -v
```

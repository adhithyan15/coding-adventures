# Perl Build Tool

An incremental, parallel monorepo build system — the Perl port of the Go build tool.

## Overview

The Perl build tool is the fourth implementation of the coding-adventures build
system, following Go (primary), Python, and Ruby. It is an educational port that
demonstrates how Perl's strengths — powerful regular expressions, native text
processing, and concise hash/list manipulation — apply to the problem of build
system construction.

```
code/programs/perl/build-tool/
    |
    +--> uses: code/packages/perl/directed-graph/  (inline until package is ready)
    |
    +--> reads: code/packages/*/BUILD files
    |           code/packages/*/cpanfile, pyproject.toml, Gemfile, etc.
    |
    +--> runs: shell commands from BUILD files
```

## Features

- **Incremental builds**: Uses `git diff` to find changed packages; only rebuilds what changed plus their transitive dependents.
- **Hardened git**: Every git command goes through `GitExec.pm`, which stops
  the repository's own `.git/config` and info files from making git run a
  program (external diff, textconv, fsmonitor, hooks, clean filters), fetch
  (lazy fetch from a partial clone, any transport), or answer with less
  (color, binary attributes, `core.worktree`, `diff.relative`, grafts, a
  forged commit-graph, fused hunks). Git starts without a shell, with the
  null device as standard input, and every call has a deadline. The git
  that runs is found by the tool on absolute `PATH` entries only, resolved
  through symlinks, and refused if it lies inside the repository; it gets
  an environment built from nothing, with `GIT_CEILING_DIRECTORIES` at the
  root's parent (#22382).
- **Fails closed**: When git gives no change list, every package is rebuilt;
  when the `ci.yml` patch cannot be read, the change counts as shared and
  every package is rebuilt.
- **Parallel execution**: Forks up to `--jobs` child processes per independent dependency group.
- **Multi-language discovery**: Classifies recognized language directories,
  including OCaml packages, and excludes exact lowercase Dune `_build`
  output from discovery and content hashing. The shared OCaml package and
  generated-directory fixtures are projected through the Perl walkers;
  this slice does not claim full discovery-registry or OCaml source-extension
  conformance.
- **Hash-based cache**: Optional content-hash cache (`Cache.pm`).
- **Declared-source metadata bridge**: A supported Starlark BUILD target carries
  its ordered `srcs` globs from the selected platform BUILD into hashing.
  Declared mode hashes matching retained files, even non-source extensions,
  plus the selected BUILD; `srcs = []` never falls back to extension mode.
  Shell BUILD files retain extension mode. Invalid detected Starlark targets
  fail closed.
- **Portable package-local source hashing**: An installed, byte-identical
  language-source-input registry selects all seven reviewed input roles by
  lane, with exact generated-directory pruning, fixed inputs in both modes,
  bounded segment-aware declared globs, and canonical repository-relative,
  length-framed SHA-256 bytes. The package
  tests consume all seven language-neutral source-collection cases and pin
  the registry digest. Refresh the packaged snapshot with
  `perl tools/sync_language_source_input_registry.pl`. This does not claim
  repository-boundary inputs, atomic native snapshots, dependency/cache
  hashing, or CLI hash-mode activation.
- **Zero CPAN deps at runtime**: Uses only Perl core modules (5.26+). Only `Test2::V0` is required for tests.

## Installation

```bash
# Install test dependencies
cpanm --installdeps --quiet .

# Build and test
prove -l -v t/
```

## Usage

```bash
# Build changed packages since origin/main
perl bin/build-tool --root /path/to/repo

# Build all packages
perl bin/build-tool --root /path/to/repo --force

# Dry run — show plan without executing
perl bin/build-tool --root /path/to/repo --force --dry-run

# Build only Perl packages
perl bin/build-tool --root /path/to/repo --language perl --force

# 8 parallel jobs
perl bin/build-tool --root /path/to/repo --force --jobs 8
```

## Options

| Flag | Description | Default |
|------|-------------|---------|
| `--root DIR` | Repository root | Current directory |
| `--force` | Rebuild all, ignore cache | false |
| `--dry-run` | Show plan, no execution | false |
| `--jobs N` | Max parallel builds | CPU count |
| `--language LANG` | Only build this language | all |
| `--diff-base REF` | Git ref for change detection | `origin/main` |
| `--verbose` | Extra debug output | false |
| `--help` | Show help | |
| `--version` | Show version | |

## Exit Codes

| Code | Meaning |
|------|---------|
| `0` | All builds succeeded (or nothing to build) |
| `1` | One or more builds failed |
| `2` | Configuration error |

## Metadata Safety

Lua `.rockspec` package metadata is decoded as strict UTF-8 before dependency
resolution. Invalid bytes fail closed with `METADATA_INVALID_UTF8`, identify
the package and repository-relative manifest, and make the CLI exit with code
2. Diagnostics never expose the checkout path or silently replace invalid
input bytes; a well-formed literal Unicode replacement character remains valid.

## Cargo Resolution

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

## Tracked-Artifact Validation

`CodingAdventures::BuildTool::Validator::validate_tracked_artifact_snapshot`
is a pure adapter over caller-supplied path and entry-kind records. It consumes
all five language-neutral fixtures, normalizes separators lexically, redacts
unsafe paths, rejects exact, case, nested, and Unicode compatibility aliases of
`node_modules`, applies Unicode-scalar length and ordering rules, and enforces
full-uppercase Windows reserved basenames. Regular, symlink, and reparse kinds
remain inert metadata; the adapter never opens or follows them.

## Orphan-Crate Validation

`CodingAdventures::BuildTool::Validator::validate_orphan_crate_snapshot`
consumes the four language-neutral orphan fixtures through a native Perl
hash-and-array boundary. It filters exact artifact components, recognizes a
runnable BUILD in the manifest directory or a component-wise `code/` ancestor,
keeps a nearer empty BUILD from masking runnable ancestor coverage, and uses the
fixed `BUILD`, `BUILD_windows`, `BUILD_mac`, `BUILD_linux`,
`BUILD_mac_and_linux` precedence.

Exemptions are portable NFC repository-relative paths. The validator redacts
unsafe spellings, detects duplicates with Unicode 17 full case folding,
enforces non-blank reasons and Windows reserved basenames, reports stale ledger
entries, and counts only active `PENDING` records. Diagnostics use Unicode
scalar path ordering plus canonical ASCII JSON detail ordering. The adapter is
pure: it never enumerates a checkout, reads a file, consults Git, launches a
process, reads the environment, follows a link, or accesses the network.

## Extra CI Toolchain Declarations

`CodingAdventures::BuildTool::ToolchainDetection::evaluate_snapshot` is the
language-native conformance boundary for toolchain detection. It accepts only
caller-owned hashes, arrays, and BUILD strings; applies platform-front
precedence; parses exact `# needs-toolchain:` declarations; and returns every
canonical toolchain flag on success. Unsupported selected languages and forced
toolchains produce the stable `TOOLCHAIN_UNSUPPORTED` diagnostic.

The Test2 suite dynamically discovers and independently consumes all 11
language-neutral `toolchain-detection-*.json` fixtures. UTF-8 byte, logical
line, and aggregate ceilings are enforced before evaluation. The production
module does not enumerate a checkout, consult Git, launch a process, read the
environment, or access the network. Production CLI and emitted-plan
integration remain a separate tranche.

Both `BUILD` and `BUILD_windows` install the declared test dependency and run
the complete Test2 suite. The Windows front uses the executor's existing
sequential fallback and verifies the real UTF-8 CLI boundary plus this
process-free declaration engine instead of skipping the package.

## Pure Graph and Diff Selection

`CodingAdventures::BuildTool::GraphDiff` implements the language-neutral graph
and diff-selection contract over caller-owned hashes and arrays. It emits
canonical prerequisite-first levels, computes dependent and prerequisite-only
closures, applies repository-boundary consumers, and enforces the shared
package, edge, path, glob, and 50-million-unit match-work ceilings.

Strict source globs are compiled before selection into Unicode-scalar tokens.
Character classes and globstar segments use bounded rolling-row dynamic
programming rather than caller-generated regular expressions. Exact recursive
BUILD fronts are selected without match-work cost. Structural failures use the
stable contract codes; cycles, work exhaustion, and unknown-path policy errors
return empty results rather than partial selections.

The module is deliberately process-free: it does not read the checkout,
invoke Git, inspect the environment, launch a child, or use the network. The
existing `GitDiff.pm` remains the host adapter; fixture loading and JSON
decoding remain test responsibilities.

Generated source-embedded Unicode 17.0.0 NFC, NFKC, full default-fold, and
full-uppercase tables keep policy independent of the installed Perl runtime's
Unicode data. Regenerate the module and its Unicode License v3 notice with an
explicit reviewed Perl 5.38.2 executable:

```bash
python code/scripts/generate_tracked_artifact_unicode17.py \
  --self-check-runtime perl \
  --perl-executable /absolute/path/to/perl
```

## Architecture

| Module | Responsibility |
|--------|---------------|
| `BuildTool.pm` | Orchestrator: wires all sub-modules together |
| `Discovery.pm` | Recursive BUILD file walk; language inference and selected-front source metadata |
| `Resolver.pm` | Metadata parsing; dependency graph construction |
| `Hasher.pm` | SHA256 content fingerprinting with bounded declared-source filtering |
| `Executor.pm` | `fork()`-based parallel build execution |
| `Cache.pm` | JSON hash cache for incremental builds |
| `GitDiff.pm` | `git diff` change detection |
| `GitExec.pm` | The one hardened way to start git |
| `Reporter.pm` | Formatted terminal output |
| `Plan.pm` | JSON build plan serialisation |
| `GlobMatch.pm` | Glob-to-regex conversion for Starlark `srcs` |
| `StarlarkEval.pm` | Starlark BUILD detection and rule mapping |
| `Validator.pm` | Build contracts plus pure tracked-artifact and orphan-crate snapshot policy |
| `ToolchainDetection.pm` | Pure bounded package and extra-CI toolchain decisions |
| `GraphDiff.pm` | Pure bounded graph evaluation and diff selection |
| `TrackedArtifactUnicode17.pm` | Generated, source-embedded Unicode 17 policy tables |

## Perl Idioms

This implementation highlights Perl's strengths:

**Regex for config parsing** — one-line dependency extraction:
```perl
while ($text =~ /requires\s+['"]coding-adventures-([^'"]+)['"]/g) {
    my $dep = "coding-adventures-$1";
    push @deps, $known{$dep} if exists $known{$dep};
}
```

**`qw()` for string lists** — no quotes or commas needed:
```perl
my @languages = qw(python ruby go typescript rust elixir lua perl starlark);
```

**`fork()` for parallelism** — Unix-native, zero-overhead:
```perl
my $pid = fork();
if ($pid == 0) {
    # child: run build commands, exit with status
    POSIX::_exit($ok ? 0 : 1);
}
# parent: waitpid for all children
```

**Slurp mode** — read entire file at once:
```perl
local $/;   # undef $/ = slurp mode
my $content = <$fh>;
```

## Dependencies

| Dependency | Source | Purpose |
|-----------|--------|---------|
| `Digest::SHA` | Core (5.9.3+) | SHA256 hashing |
| `Encode` | Core | Strict UTF-8 package metadata decoding |
| `JSON::PP` | Core (5.14+) | Cache/plan serialisation, JSON booleans, and canonical diagnostic-detail ordering |
| `File::Find` | Core | Directory walking |
| `Getopt::Long` | Core | CLI argument parsing |
| `POSIX` | Core | `fork()`, `waitpid()` |
| `Test2::V0` | CPAN (test only) | Modern testing framework |

## Tests

```
t/00-discovery.t    15 cases — package discovery, language inference
t/01-resolver.t     20 cases — dependency resolution, graph building
t/02-hasher.t       10 cases — SHA256 hashing, extension allowlists
t/03-executor.t     10 cases — parallel execution, dep-skip, dry-run
t/04-cache.t         8 cases — JSON cache roundtrip, change detection
t/05-gitdiff.t      10 cases — git diff integration, transitive deps
t/06-reporter.t      5 cases — output formatting
t/07-starlark.t      8 cases — Starlark detection, command generation
t/08-glob-match.t    8 cases — glob pattern matching
t/09-plan.t          3 cases — build plan serialisation
t/10-integration.t   2 cases — end-to-end pipeline
t/11-validator.t       BUILD/CI contracts and shared snapshot validation fixtures
t/12-ci-workflow.t     canonical CI workflow validation
t/13-resolution-utf8.t shared fixtures — strict Lua rockspec UTF-8, CLI diagnostics, Cargo link tables
t/14-toolchain-detection.t all 11 neutral extra-CI toolchain snapshots and limits
t/15-graph-diff.t  exact eight graph and twelve diff-selection fixtures plus bounds
t/17-cargo-link-tables.t 46 Cargo manifest shapes, byte BOM/CRLF, duplicate and rename edges
t/18-gitexec.t     33 cases — hardened git: planted programs, no fetch, hidden
                   changes, fail-closed answers, deadlines, launch ratchet
```

Run all tests:
```bash
prove -l -v t/
```

The same command is the package's real Windows BUILD front.

## Comparison with Other Implementations

| Feature | Go | Python | Ruby | Perl |
|---------|-----|--------|------|------|
| Parallelism | goroutines | ThreadPoolExecutor | Concurrent::ThreadPoolExecutor | fork() |
| Config parsing | string scanning | re module | regex | native regex + /g |
| JSON | encoding/json | json stdlib | JSON gem | JSON::PP (core) |
| Directory walk | os.WalkDir | os.walk | Pathname.find | File::Find (core) |
| CLI parsing | flag stdlib | argparse | OptionParser | Getopt::Long (core) |
| Hashing | crypto/sha256 | hashlib.sha256 | Digest::SHA gem | Digest::SHA (core) |

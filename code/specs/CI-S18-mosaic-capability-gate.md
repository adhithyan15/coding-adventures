# CI-S18: Mosaic crates run the Rust capability analyzer

Status: phase 1 (T3a, #22274). Mechanism: `code/scripts/mosaic_capability_policy.py`.
Data: `code/specs/data/mosaic-capability/allowlist.json`.

## Why

`ca-capability-analyzer-rs` (VER08a) failed on many Mosaic crates and no
workflow ran it, so nothing noticed. A manifest that could not even be loaded
(exit `2`) survived a whole pull request (#22274).

## The set of crates

1. **Named.** Every tracked `Cargo.toml` whose directory or package name,
   case-folded, contains `mosaic` or starts with `mos` (moslayout, mosmodel,
   mosstyle). A new such crate is in the gate unless it is excluded with a
   reason. The exclusions are the MOS-transistor and MOS 6502 hardware crates.
2. **Dependents.** Every crate with a normal or build path dependency on a
   named crate.
3. **Closure.** Every in-repository path dependency of those, transitively:
   normal, build and per-target tables and optional ones. Dev-dependencies are
   left out, because they are not shipped. A crate reached this way cannot be
   excluded.

**Cargo is the authority on the closure.** Cargo can send a dependency into the
repository in many ways, so in the `setcheck`, `full` and `reconcile` modes
`check` asks it: `cargo metadata` (nothing is
built) over every workspace that holds a gated crate, run in the crate's own
directory so that the same `.cargo` configuration applies, with all features.
Every package on a normal or build edge whose files are inside the repository
joins the set. This covers `[patch]` in a manifest, for direct and transitive
dependencies, `[replace]` and `package.workspace`. Redirections in cargo
configuration are refused outright (see below). A path dependency that
leaves the repository is an error, and so is one `cargo metadata` cannot
resolve. The script's own reading of manifests only picks the named crates and
dependents, and gives `select` a first view; its result is added to cargo's,
never used to remove from it. `--locked` is used where there is a
`Cargo.lock`. A fresh machine needs one `cargo fetch`.

### Build-time tools

The gate is for crates **shipped** in Mosaic UI products. A tool that only
runs at build or CI time is listed, by crate directory with a reason, in
`BUILD_TOOLS` in the gate script. It is not a root of the set: rules 1 and 2
do not pick it, so what only it depends on is not pulled in. Today the list
holds one entry, `mosaic-warrant-gate` (build-time verification tool; not
linked into any shipped Mosaic crate).

`check` and `select` refuse an entry that the name rule does not pick, or that
any crate of the set ships with: a normal or build dependency, at any depth,
as the manifests or cargo see it. They also refuse any other crate, Mosaic
or not, whose manifest has a normal or build path dependency on a listed
tool (harness crates aside): such a crate's only route into the set may be
the tool, and then neither it nor the tool's code it ships would be analysed.
Together these stop the list hiding a shipped crate, as far as cargo and the
manifests are read (see Limits for dependents reached only by redirection).
Dev-dependencies do not count, as in rule 3. The list is not
`exclusions.json`: that only stops a crate being a seed by name, and this tool
also depends on Mosaic crates, so rule 2 would pull it back in.

Why (#24280): #23708 (the gate) and #23955 (which added
`mosaic-warrant-gate`) merged in a race. Neither was tested with the other,
and `main` failed: the tool brought itself, `warrant-grammar`,
`test-bootstrap`, `sha256` and `zeroize` into the set with no data files.
Removing the entry brings them back.

Review: the list is in the gate script, so a change to it shows in the diff
and checks every crate, and a unit test pins its exact contents. With
`--base-ref`, a new entry that takes a crate with base data out of the set
already fails, since that crate still has a `Cargo.toml`. **Gap:** unlike a
new line in `exclusions.json`, a new entry that only removes crates with no
base data (new ones) is not refused mechanically, and neither list has a
code-owner rule.

**Harness crates** under `code/packages/mosaic/` and `code/programs/mosaic/`
are component sources with a `Cargo.toml` that only hosts tests. They have no
data file. The analyzer must report no finding on them, and a harness
manifest, if there is one, declares nothing.

## The data

`code/specs/data/mosaic-capability/`:

- `crates/<path under code/>.json`, one per crate in the set, with the keys
  `findings` (kind to count), `capabilities` (`category:action:target`),
  `exceptions` (banned constructs) and, for a moved crate only, `moved_from`;
- `exclusions.json`, crate directory to reason.

One file per crate, so two changes that fix different crates do not conflict.

## Rules for a checked crate

A check fails when:

- the crate has no data file or no `required_capabilities.json`, or its
  manifest's `package` is not `<rust|wasm>/<directory name>`;
- the analyzer cannot load or analyse it (exit `2`), cannot be built, crashes,
  times out, or prints anything this script does not fully understand. A run
  has one 15-minute deadline, output is capped in bytes and report lines in
  length;
- it has a source path with characters outside `[A-Za-z0-9_./-]`, because a
  file name could then imitate the report's punctuation;
- it is in the base data, still has a `Cargo.toml`, and is no longer in the
  set (a package rename, say);
- it has more findings of a kind than its data file records, or fewer (fixing
  a finding lowers the entry in the same change);
- its manifest's capabilities or exceptions differ from the recorded ones;
- it says `moved_from` a crate that still has a data file or a `Cargo.toml`,
  or that another crate also claims.

With `--base-ref`, comparing its data file with the data at that ref:

- a crate that had a data file may not raise any kind;
- a crate new to the data starts at zero, unless `moved_from` names a crate
  the base had and this change removes; it then carries at most that much;
- no new exclusion.

A finding's **kind** is its code plus what was found: `CAP001:fs:read:*`,
`CAP002:unsafe_code`, `CAP003:$..::..`. Counting by kind, not by crate, means
a `net:connect` cannot be swapped in for a removed `fs:read`. A manifest
declaration silences a finding, so it is recorded in the data file, where
review sees it.

## When it runs

No check runs on every pull request. In `detect`,
`mosaic_capability_policy.py select` turns the list of changed files into one
verdict:

| mode | when | what runs, in the `contracts` job |
| --- | --- | --- |
| `none` | no gated crate changed | nothing; the step shows as skipped and the selector prints `not run` |
| `crates` | a changed file is inside a gated crate or a crate's data file changed | the selected crates. No `cargo metadata`: the recorded set stands |
| `setcheck` | a file changed that can move the set (below) | cargo recomputes the set; only crates that disagree with the data, and any changed ones, are analyzed (none: no analyzer build) |
| `full` | the analyzer, the gate, its tests, `cargo_lockfiles.py`, the exclusions, `mise.toml` or the root `.cargo/config[.toml]` changed, or the question cannot be answered | every crate, the totals against the base ref, and the unit tests |
| `reconcile` | a full build of `main` (the schedules, or a manual full build) | every crate, the history rule below, and the unit tests |

The build plan is not used: its affected packages include a changed package's
dependencies and dependents, whose findings cannot have changed (below).

The analyzer is built once per run. A step keyed on the changed files was
chosen over a line in each crate's `BUILD`: a `BUILD` line runs on every
platform, would rebuild or locate the analyzer 99 times, and a new crate could
forget it.

`select` also does these, on every run, at no cargo cost:

- **Drift.** Crates in the manifest-derived set without a data file, and
  data files whose crate no longer has a `Cargo.toml`, are added to the
  selection when a manifest or another input that can change the crate
  set changes. A source or documentation change checks crates it touches,
  including any membership or data mismatch for those crates. A change to
  a crate's data file checks that crate. Full reconciliation on `main`
  catches drift inherited by unrelated changes. A file in the data directory
  that is no crate's data file means `full`.
- **Names.** A pull request chooses directory names. Only
  `code/(packages|programs)/[a-z0-9_-]+/[A-Za-z0-9_.-]+` is written out; any
  other chosen crate means `full`. The workflow accepts exactly two verdict
  lines, and passes the crate list as one quoted argument. `check` fails on a
  crate that is neither in the set nor in the data at head or base.
- **Wiring.** When `ci.yml` changed, its two steps and two job outputs are
  compared with the text pinned in the script, and `select` fails if they
  differ, or if the `contracts` job sets `if`, `continue-on-error`, `defaults`
  or `env` for all its steps. This runs in `detect`, so removing the gate's
  step does not remove the check on it. It is a tripwire against accidents,
  not a control: a pull request controls the workflow that judges it.

## Nothing may stand between cargo and what it reads

A later redirection is only seen if the file that makes it is one of those
above. So:

- **Links and submodules.** No tracked symbolic link (mode 120000) or
  submodule (160000) is allowed anywhere in the repository. It has neither.
- **Configuration is an allowlist.** Every `.cargo/config[.toml]` at or above a
  gated crate, and the root's, may set only what the tree's files use:
  `target.<triple>.linker` (`rust-lld`, `lld-link`) and `rustflags`
  (`-C link-arg=--...`). Everything else is refused, `patch`, `source` and
  `paths` included. Allowing one of those later must also extend
  `can_redirect` to the paths it names, or a change there goes unseen.
- **Scripts.** Both CI steps run `python3 -I`, the gate appends (never
  prepends) its directory to the import path, and `select` answers `full` for a
  changed file or package under `code/scripts` named like a standard-library
  module.
- **Programs.** `cargo metadata`, `cargo fetch` and the analyzer build get
  `RUSTC` set to the pinned compiler and empty wrapper variables, which beat
  any configuration. The analyzer is built from a private directory, so the
  repository's configuration does not apply to it.
- **The tree.** `check` fails if `git status --untracked-files=all` or
  `git diff HEAD` differs after it ran. When `CI` is set and the tree was
  already changed before it started, it prints a note and goes on: earlier
  steps in the same job (the docs rebuild, dependency installs) may leave
  files, and failing on them would make the gate red for another step's
  reason. The before-and-after comparison still sees every change the gate
  itself makes, including a further edit to an already-modified file.

Each of these makes `select` answer `full` and `check` exit 2.

## Named Rust extern context

The optional `extern-context` command records evidence for one ordinary Rust
library on the Linux metadata worker. It requires `--crate`, the exact clean
checkout with `--head`, an approved installed pinned Rust toolchain with
`--trusted-toolchain`, independently approved `--toolchain-fingerprints`, and a
protected offline cache with `--trusted-cargo-home`. These inputs belong to the
protected caller and must be outside the checkout. The command refuses inherited
compiler overrides and unapproved Cargo config. The fingerprint JSON uses schema
`mosaic-rust-toolchain-v1` and contains `version`, `host`, and `sha256` with
`cargo`, `rustc`, `compiler_driver`, and `stdlib` digests. The command verifies
these digests before running either tool and again before reporting evidence.

Cargo resolves all features and all dependency target conditions with `--locked`
and `--offline`. The evidence includes the actual library target, edition,
effective extern names and their conditions, the exact checkout and tracked
inputs, and fingerprints of Cargo, rustc, its driver and its native standard
library. An unresolved, redirected or ambiguous context fails the command.
An effective dependency named `std` remains in the output.

Use `--resolve-from DIR --target TRIPLE` to resolve the named library while
it is a dependency of a consuming package or program. The manifest path and
library target identify the selected node. The target must be the approved
native host. In addition to the complete all-feature graph, Cargo resolves a
locked native graph with default features. The native graph must identify the
same target and reach it through ordinary dependencies. The full graph still
supplies the conservative union of effective extern bindings across all conditions.
The output binds the consuming manifest and lockfile, native target and both
graph digests. Custom targets, feature-only reach and missing evidence leave
the context unavailable.

This command provides evidence only. It does not alter selection, finding
classification, declarations, or the ratchet. A later consumer must establish
Rust source scope and bind the proof to the same target and compiler context
before recognizing a standard-library operation.

The analyzer library can inspect lexical scope from this receipt outside the
checkout. The inspection checks the named manifest and `src/lib.rs` bytes and
reports ordinary module declarations under an explicit `extern crate std;`
when the root structure is unambiguous and the extern graph contains no `std`
dependency. Its output describes lexical scope. It does not establish proof
origin or item resolution, and ordinary analysis keeps its full diagnostics.

Add `--module NAME` to `extern-context` to bind one conventional library
module's exact source bytes in the same receipt. Root inspection can then describe structured
OS-string type and constructor locations in that declared module, excluding
macro arguments and unsupported lexical contexts. Unix native-byte
construction requires the direct `cfg(all(test, unix))` test module. The
reported character ranges refer to the bound source. The regular analyzer
continues to report the full set of findings.

## Protected extern evidence issuance

`mosaic_protected_extern_issuer.py` can collect optional evidence on an
isolated worker with separate issuer and subject checkouts. The worker
supplies an authenticated issuer revision and the exact PR base, head,
synthetic merge commit and tree. The launcher checks the ordered parents and
tree against the local subject and verifies its own collector inputs against
the issuer revision. It resolves only the named contexts with the approved
compiler and offline locked cache. If any requested context fails, it emits
no evidence. The result states exactly which contexts it covers.

The protected worker must establish the issuer identity before launching any
script. Use an independently controlled job, exclusive worktrees, an approved
offline registry cache and fingerprints, and a system-only `PATH`. Invoke
Python with `-I`. The required Git environment is `GIT_CONFIG_NOSYSTEM=1`,
`GIT_CONFIG_GLOBAL=/dev/null`, `GIT_NO_REPLACE_OBJECTS=1`,
`GIT_NO_LAZY_FETCH=1` and `GIT_TERMINAL_PROMPT=0`. Any additional `GIT_`
variable is refused. Use a Git version that honors offline object access and
materialize the actual tracked inputs before launching the collector.

The ordinary PR contracts job uses the PR's workflow and local action code.
Its artifacts do not supply protected issuer provenance. A protected consumer
needs an authenticated handoff, complete coverage of the actual build contexts
and an independent match to the exact subject bytes before relying on this
evidence. The existing Cargo lock check may populate the registry index, but
it does not supply the offline crate sources needed by this collector. The
launcher leaves existing required jobs and finding verdicts in force.

## What can change a finding

Only a crate's own files, so a crate is checked when they change. The analyzer
(`code/packages/rust/ca-capability-analyzer/src`) is given the crate directory
and reads three things, all inside it (`lib.rs`):

```rust
let manifest = load_manifest(package_dir)?;
let sources = discover_sources(package_dir)?;
let cargo = analyze_cargo_toml(package_dir).map_err(AnalyzerError::Parse)?;
```

- `manifest.rs`: `package_dir.join("required_capabilities.json")`, refused if
  it is a symbolic link.
- `cargo.rs`: `package_dir.join("Cargo.toml")`, refused if a symbolic link. No
  other manifest: for an inherited `edition.workspace = true` "the value lives
  in another file", and the edition is then treated as unknown.
- `scanner.rs`: `collect_rs_files(package_dir, package_dir, 0, &mut files)?;`,
  which walks downwards and returns `ScanError::SymlinkDetected` for a link.

It follows nothing that points elsewhere. It does not expand macros, and it
records the two ways source can name another file as findings (CAP003) without
opening it:

```rust
// rules.rs
reason: "code pulled in by include! is not scanned",
// parser.rs
"#[path] module redirection is not tracked",
```

A `Cargo.toml` target path outside the scanned files is likewise reported
(`"{key} points outside the scanned source set"`), not read. `include_str!`
and `include_bytes!` embed data, which the analyzer never reads. So no change
outside a crate's directory can change its findings. What else decides them is
the analyzer itself, and a change to it means `full`. **A change that makes the
analyzer read outside the crate directory must widen `full` to whatever it
reads.**

## What can move the set

`setcheck` is chosen when a changed file is one of these, for the crates that
are recorded or that the manifests put in the set at head:

- a `Cargo.toml` inside such a crate's directory;
- a `Cargo.toml` or `Cargo.lock` in a directory at or above one (its
  workspace root is there), or in a root it names with `package.workspace`;
- a `.cargo/config` or `config.toml` at or above one.

Any other `Cargo.toml` or lockfile runs nothing. This is enough because of what
Cargo reads to resolve a crate:

| to move the set by | something here must change |
| --- | --- |
| a new or removed path dependency | the depending crate's manifest; it is in the set, or the manifests now put it there |
| `[workspace.dependencies]`, `[patch]`, `[replace]` in a manifest | the workspace root's manifest, or the crate's own |
| `[patch]` or source replacement in cargo configuration (refused) | a `.cargo` file at or above the crate |
| `package.workspace` | the crate's manifest, then the named root's |
| another workspace member enabling a feature of a shared dependency | the workspace lockfile, which records each package's edges |

A registry crate cannot carry a path dependency of its own; only the
redirections above can give it one. A vendored crate inside the repository is
itself in the set, so its manifest counts. A new Mosaic-named crate is in the
set by its name. A lockfile of a workspace that holds gated crates (the large
one at `code/packages/rust`, say) does count, so a dependency bump there runs
`setcheck`.

`setcheck` needs the registry crates' manifests. No job caches
`~/.cargo/registry`, so a fresh runner downloads them (under 100 MB
compressed). `cargo metadata --filter-platform` would roughly halve that, but
drops the dependencies of other platforms from the answer, so it is not used.

## Reconciliation

Two pull requests can each pass and still drift together, because neither was
checked against the other. A full build of `main` therefore judges the whole
set: missing and orphan data files, stale entries, the closure, and the
totals. No kind's total may exceed **the lowest it has been** at any
first-parent commit that changed the data. No ceiling file is needed, and the
run turns green again once the total is back down.

## Limits

- The baseline records findings; it does not judge them.
- A build-time tool is not analysed by this gate, and a change to it runs
  nothing here.
- The analyzer does not look at `tests/`, `benches/`, `examples/` or
  third-party dependencies (VER08a G-1, G-5).
- Two findings of one kind in one crate are interchangeable.
- An analyzer change that detects more cannot raise the data; the same change
  has to fix what it found. A deliberate new baseline means changing the gate.
- Renaming a crate's directory so that it leaves the set removes it from the
  gate, and another crate in the same change can claim its counts with
  `moved_from`: the gate cannot tell where the code went.
- A crate with a Mosaic name outside `code/packages` and `code/programs` is not
  a seed.
- The closure is what `cargo metadata` says when run in a gated crate's
  directory. A build given other configuration (`--config`, environment
  variables, `CARGO_HOME`, another working directory) is not seen.
- A pull request that adds a redirection without updating the lockfile Cargo
  would need, in a file not listed above, is left to reconciliation.

- A base data file may disappear with its crate's directory (a deletion, or a
  rename out of the gate). Requiring `moved_from` or an exclusion there would
  leave a real deletion no way through, so it is not required.
- The workspace `Cargo.toml` and `Cargo.lock` are not gate paths: adding any
  crate would then be a full run. The analyzer has no dependencies and no build
  script, so only `[profile]` could reach it.
- The allowlist covers configuration inside the repository. `CARGO_HOME` and
  files above the checkout belong to the machine and are trusted.
- Dependents are found by reading manifests only. A crate that reaches a seed
  only through a cargo redirection (`[replace]`, a `[patch]`, and so on)
  is not pulled in, even in `full`, because `cargo_reached` starts from the
  manifest-read set. Follow-up: take reverse edges (normal and build) from the
  `cargo metadata` resolve graph. That is cheap for other members of a
  workspace already resolved; covering the rest means resolving every
  workspace in the repository, not only those that hold a gated crate.
- A `git =` dependency on this repository's own URL counts as external, like a
  registry crate, so in-repository code reached that way is not in the set.
  The configuration allowlist refuses `source` replacement altogether, but a
  plain `git =` dependency in a manifest is not refused. Follow-up: refuse
  every git dependency in every tracked manifest under `code/packages` and
  `code/programs`. There are none today, and refusing all of them avoids
  matching the many spellings of one URL.

## Later phases

T3b and T3c separate test-only findings from production ones and drive the
baseline to zero.

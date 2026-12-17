# Build Tool Language Rules — rules and toolchains as documented, versioned units; BUILD files generated, not committed

**Status:** Draft for review. Nothing in this document is active until the
phase that activates it (§11) lands.

**Follows:** [`build-tool-package-inputs.md`](build-tool-package-inputs.md),
which moves package *inputs* into per-package append-only logs and, in its
§17, sets the end state this document works toward: every build fact in
per-package logs or shared rules, and BUILD files generated at build time.

**Builds on:** [`KILN00-kiln-build-system.md`](KILN00-kiln-build-system.md)
§6.3 (tier-2 rule files, and "a rule's fully expanded text is part of the key
of every action that uses it"), [`KILN01-language.md`](KILN01-language.md)
(open questions 1 and 3, rule versioning and the `load` path form, which
§3.1 answers), and the existing
toolchain pin policy in `mise.toml`, `code/specs/data/toolchain-pins.json` and
`code/scripts/toolchain_pins.py`.

**Implementation standard:** [`KILN18-hermetic-verified-roadmap.md`](KILN18-hermetic-verified-roadmap.md)
§1. The logic this document calls for lands as VER-compliant Go library
packages, which take capabilities as arguments and are tested against the
simulated host. The Go build tool and Kiln both consume them, so no work is
lost when build-tool retires.

**Runs inside:** [`KILN17-plugin-pipeline.md`](KILN17-plugin-pipeline.md).
Rule units, scanners, toolchains, discovery and the legacy-front renderer
described here are plugins in that model: steps that tap its hooks
(KILN17 §9). This document fixes what those plugins must do. KILN17 fixes
how plugins are loaded, keyed, cached and composed.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

---

## 1. The problem, measured

**Build logic is copied into thousands of files.** At this document's base
commit the repository has 11,534 committed BUILD fronts: 6,469 `BUILD`, 4,989
`BUILD_windows`, 74 `BUILD_linux`, one `BUILD_mac` and one
`BUILD_mac_and_linux`. In the 30 days
before this draft, 748 of the 1,560 commits on `main` (48%) touched one, with
1,777 additions and 4,622 modifications. About 64% of the changed lines were
dependency lists, install chains or `PYTHONPATH` paths.

Most of that text is either boilerplate or a copy of something a manifest
already says:

- The median BUILD file has one non-comment line.
- Comparing `BUILD` bodies with comments and blank lines removed: Haskell's
  220 have 24 distinct bodies, and the five most common cover 198 of them.
  The five most common also cover 506 of Go's 638, 227 of Ruby's 325 and 229
  of Elixir's 298.
- Python's 553 `BUILD` files have 464 distinct bodies, almost entirely because
  each spells out its own transitive `PYTHONPATH` chain, for example
  `PYTHONPATH="src:../test-bootstrap/src:../sql-backend/src:..."`. That chain
  is the package's dependency closure, which `pyproject.toml` path
  dependencies already describe. Getting it wrong by hand is common enough to
  be a standing lesson ("BUILD files must install ALL transitive dependencies
  in leaf-to-root order").
- 2,640 BUILD fronts carry a `# build-tool: deps=...` header, another copy
  of the dependency graph.
- Each `BUILD_windows` mostly restates its `BUILD` for another shell, so a
  change is made twice and the two drift.

**A toolchain upgrade tests nothing.** `mise.toml` is already the single
source of truth for toolchain versions, and `code/scripts/toolchain_pins.py`
already fails CI if a workflow disagrees with it. But the build graph does not
connect a toolchain to the packages that use it. Changing `python = "3.13.17"`
in `mise.toml` today selects only Kiln's own tests (the
`kilnToolchainPinPaths` row in the Go tool's `repository_inputs.go`). Not one
Python package is re-tested on the upgrade PR. Breakage shows up a day later
in the daily full build, or in an unrelated PR that happens to select the
broken package. The version string itself is also repeated in 33 tracked
files for Python and 81 for Rust.

**Rules exist, but not as maintained units.** There is already a
`code/packages/starlark/library-rules/` package (`python_library.star`,
`rust_library.star` and seven more), loaded by only 87 BUILD fronts,
with one shared `CHANGELOG.md`. KILN00 §6.3 designs rule files in
`code/kiln/rules/<name>.rule`, but none exist, and KILN01 leaves rule
versioning open.

## 2. Principles

1. **A language rule is a maintained unit, documented and changelogged in one
   place.** How Python libraries are tested is written once, in the Python
   rule, with a README explaining it and a changelog recording every change.
2. **A toolchain version is written once.** `mise.toml` (plus
   `toolchain-pins.json` for CI-only tools) stays the single source. Every
   other place that needs the version reads it from there.
3. **A rule or toolchain change re-tests every package that uses it.** The
   rule's identity, including the versions of the tools it declares, is part
   of every bound package's key and of change selection. A Python upgrade is
   one PR, and that PR's CI shows everything it breaks.
4. **Dependencies come from the ecosystem's own manifest.** `Cargo.toml`,
   `package.json`, `pyproject.toml`, `go.mod`, `mix.exs`, `*.cabal` and so on
   already list them. Rules scan manifests; nobody copies the graph by hand.
5. **Packages record only their exceptions.** A package's own log
   (build-tool-package-inputs.md §4) holds the few facts its rule and manifest
   cannot express: an extra step, a parameter, extra inputs. Most packages
   record nothing.
6. **BUILD files are generated, never committed.** The tool renders a BUILD
   front from rule, manifest and log at build time, runs it from a private
   directory, and can print it on request.
7. **The build tool still knows languages, not this repository.** Rules are
   repository-owned (and designed to be publishable as a standard rule
   library); the tool reads them like any other input. Nothing about a
   specific package is compiled into a tool.

## 3. Rule units

### 3.1 Layout

Each rule is its own directory under `code/kiln/rules/`:

```
code/kiln/rules/python_library/
  python_library.rule     the rule, in KILN00 §6.3 tier-2 syntax
  README.md               what the rule does, its parameters, examples
  CHANGELOG.d/_meta.md    sharded changelog entry point
  CHANGELOG.d/*.md        one file per change
  vectors/                golden expansions for the conformance surface
```

This refines KILN00 §6.3's flat `code/kiln/rules/<name>.rule` into one
directory per rule, so that each rule can carry its own documentation and
changelog. `load("python_library")` resolves a rule by name to
`code/kiln/rules/<name>/<name>.rule`. This answers KILN01 §9 open question 3
in favour of names only. The mechanism is a grammar: rule, scanner and tool
names MUST match `^[a-z][a-z0-9_-]{0,63}$`, wherever they appear (`load`,
`use`, `@recipe:rule`, `defaults.json`, `tools:`). Anything else, including
`/`, `\`, `.` or `..`, is refused with `BUILD_RULES_BAD_NAME`, so no name can
reach a file outside its unit. Platform overlays (KILN00 §6.2) live in the
same directory as `<name>.<host>.rule` and belong to the unit.

**Rule versioning.** A rule file's first non-comment line is
`kiln-rule 1`, as KILN01 §2 proposes (answering its §9 open question 1).
That version is the *language*
version of the rule file. A rule's *content* is versioned by its identity
(§3.3), not by a hand-maintained number: any change to its expanded text or
to the tools it uses is a new identity, and the changelog says what changed
and why.

### 3.2 The changelog is required

A change to a rule unit's `.rule` file MUST add at least one shard to that
rule's `CHANGELOG.d/`, saying what changed, why, and what a package author
might need to do. A required check enforces this (§9). The sharded layout
means two PRs changing the same rule do not conflict on the changelog.

The existing `library-rules` package (`code/packages/starlark/library-rules/`)
is migrated into rule units in phase 2 (§11). Its single `CHANGELOG.md`
becomes the first shard of each new rule's `CHANGELOG.d/`.

### 3.3 Rule identity

A rule's **identity** is the SHA-256 of a domain-separated frame over:

1. the exact bytes of the rule file and of every platform overlay in its
   unit;
2. the identity of every rule it `use`s, recursively (cycles are an error);
3. for every tool it declares in `tools:`, the **toolchain identity** (§4);
4. for every scanner it invokes in `deps: scan ...`, the scanner's identity
   (its pinned binary or source digest, §5.2).

So a rule's identity changes when its text or an overlay changes, when a
rule it builds on changes, or when one of its tools is upgraded.
Documentation and changelog files are not part of the identity: editing the
README rebuilds nothing.

Rule identity drives **selection** (§6). It is not the whole cache key: the
bytes that actually run come out of a renderer that lives in the build tool,
so the key also binds the rendered front and the renderer's identity (§6).

### 3.4 What a rule may do

Rules use KILN00 §6.3's tier-2 language: parameters, `if` on parameters,
pure functions, `use`. No I/O, no environment reads, no unbounded
computation. Anything that needs to look at the world (which packages a
manifest depends on) is a scanner tool (§5.2), run as a step and keyed like
any other input. This keeps a rule's expansion a pure function of its
inputs, which is what makes the identity in §3.3 meaningful.

### 3.5 Capture

Every rule-side input is admitted under the same rules as log shards
(build-tool-package-inputs.md §4.4 and §8.1). That covers rule and overlay
files, scanner units, `defaults.json`, `mise.toml` and `toolchain-pins.json`.
Each must be:

- tracked in the index;
- a regular file, read without following links;
- strictly parsed, within bounds; and
- captured once, at plan time, in the run's single capture.

Identity, expansion and rendering all use the captured bytes. Nothing is
re-read from the checkout later in the run, so an earlier build step that
rewrites a rule file in the checkout cannot change what a later package
runs.

## 4. Toolchains in one place

### 4.1 The source of truth

`mise.toml` remains the single source of toolchain versions, and
`code/specs/data/toolchain-pins.json` the source for CI-only tools and
reasoned deviations, exactly as `toolchain_pins.py` already enforces. This
document adds two things:

- **A toolchain unit** at `code/kiln/toolchains/` with a `README.md`
  describing each managed tool, how it is installed on each CI host, and how
  to upgrade it; and a `CHANGELOG.d/` in which every version change MUST add
  a shard (enforced, §9). A Python upgrade is then documented in one place,
  next to the version it changed.
- **A toolchain identity** for each tool name: the SHA-256 of
  `(tool name, exact version string, source file, platform-specific install
  pin if any)`. The build tool computes it at runtime from `mise.toml` and
  `toolchain-pins.json`, never from a literal.

### 4.2 Workflows read the version, rather than repeating it

Today the version string is repeated across workflows (33 files mention
`3.13.17`, 81 mention `1.100.0`), held in agreement by
`toolchain_pins.py check`. In phase 4 (§11) each workflow's setup step reads
its version from `mise.toml` instead, for example through one small
composite action that outputs the pinned versions. `toolchain_pins.py` then
checks that no workflow carries a literal version at all, except the
reasoned deviations already listed in `toolchain-pins.json`. An upgrade
becomes a one-line change plus a changelog shard.

### 4.3 The tool that runs must be the tool that was declared

A rule MUST declare in `tools:` every tool its expansion invokes. Before a
package's first step, the build tool resolves each declared tool and probes
the resolved binary's version (KILN00 §15.1 item 5). It then compares that
version with the one in the toolchain identity:

- **Tool missing or a different version:** the package fails with
  `BUILD_RULES_TOOL_MISMATCH`.
- **Host excluded by the rule's `hosts:` line:** the package is reported as
  `skipped`. A skipped result is never cached and never reported as a pass.

Rules MUST NOT render today's `if command -v cabal ...; else echo
skipping; fi` pattern. 198 of the 220 Haskell BUILD files contain it, and it
exits 0. A missing or failed tool install that turns into a cached pass is
exactly how an upgrade ends up testing nothing.

The probe runs with the same working directory, environment and `PATH` as
the package's steps. Per-directory version selectors could otherwise make
the probe and the steps see different tools:

- Anywhere in a package's tree, these files are refused
  (`BUILD_RULES_VERSION_SELECTOR`): `mise.toml`, `.mise.toml`,
  `.tool-versions`, `rust-toolchain`, `rust-toolchain.toml`,
  `.python-version`, `.ruby-version`, `.node-version`, `.nvmrc` and
  `global.json`. So is a `with-compiler:` field in a cabal project file.
- A rendered word starting with `+` in tool position, such as
  `cargo +1.80`, is refused.
- Environment variables that select a version are removed from the step
  environment, and a rendered word that sets one is refused. These include
  `RUSTUP_TOOLCHAIN`, `MISE_*_VERSION`, `PYENV_VERSION`, `RBENV_VERSION` and
  `UV_PYTHON`.
- Tools that switch versions on their own are pinned to the probed one:
  `GOTOOLCHAIN=local`, `UV_PYTHON=<probed path>` and
  `UV_PYTHON_DOWNLOADS=never`.
- From phase 5 the probe also runs in every working directory a rule's
  steps use (`in <dir>:`), not only the package root.

From phase 5, rendered fronts run with a `PATH` built for the run. It holds a
shim directory with only the declared tools, plus a fixed, documented base
set (the shell and its core utilities); that set is part of the renderer
identity (§6). The shims point at the concrete binaries that were resolved
and probed, never at version-multiplexing proxies such as mise or rustup
shims. A tool the rule did not declare then fails to resolve, instead of
running outside the key.

## 5. From rule, manifest and log to a BUILD

### 5.1 Binding a package to a rule

A package's rule is chosen in this order:

1. its log's `@recipe:rule` key, if present (build-tool-package-inputs.md
   §4.1 grows this namespace, below);
2. otherwise the **default rule** for its discovery language and kind
   (library or program), from a small repository-owned table at
   `code/kiln/rules/defaults.json`, itself a documented, changelogged file.

The defaults table names rules, never packages. It changes when a language
gains a new default, not when a package is added.

### 5.2 Dependencies from manifests

A rule declares how dependencies are found, for example
`deps: scan py-path-deps pyproject.toml` or `deps: scan cargo-path-deps
Cargo.toml` (KILN00 §6.2). A **scanner** is a small, pinned tool with its own
unit under `code/kiln/scanners/<name>/` (README, changelog, golden vectors).
It reads only the named manifest, bounded and strict, and outputs graph keys.
Its output is keyed like any other step output.

This replaces both the `# build-tool: deps=` header and the hand-written
install chains. For Python, the rule computes the `PYTHONPATH` closure from
the scanned dependencies, so the leaf-to-root ordering lesson stops being
something people must remember.

### 5.3 Package exceptions in the log

A package's log gains a second namespace, `@recipe:`, with the same shard,
tombstone and conflict rules as `@inputs:`:

| Key | Value | Meaning |
|---|---|---|
| `@recipe:rule` | `{ "rule": "<name>", "why": "..." }` | Use a rule other than the default |
| `@recipe:param:<name>` | `{ "value": <json>, "why": "..." }` | Set a rule parameter |
| `@recipe:extend:<phase>:<label>` | `{ "argv": [...], "why": "..." }` | Add a step to `fetch`, `build` or `test`, after the rule's own steps, in label order |

Most packages have none of these. A package whose BUILD today differs from
its language's common template gets exactly the keys that express the
difference, generated mechanically during migration (§10).

Recipe values are bounded and typed so that none of them can carry
authority:

- **Values.** A rule declares each parameter's type as string, boolean or
  list of strings. Each string is at most 1,024 bytes, and each list (and
  each `extend` argv) has at most 256 entries. A value fills only a
  parameter the rule declares. No value can reach `pass`, `env`, `tools`,
  `network`, `isolation`, `pinned-by` or `state`. The `pass` allowlist and
  the secret-name lint run on the expanded result, not on the rule text.
- **Rule switches.** `@recipe:rule` may name only a rule that declares the
  package's language and kind.
- **No `fetch` extensions.** `@recipe:extend:fetch:*` is not allowed in this
  version. Fetch belongs to rules, so a package cannot route around a rule's
  fetch design (for example `npm ci --ignore-scripts`). Only `build` and
  `test` extensions exist.

### 5.4 Rendering and running

At plan time the tool, for each selected package:

1. replays the package's log (inputs and recipe namespaces);
2. resolves its rule and the rule's identity from the capture (§3.5);
3. runs the rule's scanners to get dependencies;
4. expands the rule with the package's parameters and extensions; and
5. renders the result as the BUILD front for the current host (`BUILD` or
   `BUILD_windows` today; a `kiln 1` BUILD when native Kiln execution
   arrives).

**Rendering never splices text into a shell line.** Every command in an
expansion is an argv. The renderer quotes each word for the target shell
with a specified escaper, one per host, covered by golden vectors. Some
words are refused with `BUILD_RULES_UNSAFE_WORD`:

- on every host, any word containing NUL, CR or LF, because the executor
  reads fronts line by line and a newline would add a command;
- on Windows, any word containing `%`, `!`, `"` or `^`, because `cmd.exe`
  expands or reinterprets these even inside quotes.

The Windows escaper also follows `CommandLineToArgvW`'s rules for backslashes
before a quote, so a word ending in `\` cannot merge with the next argument.
A package directory name used as `$package` must match
`[A-Za-z0-9_][A-Za-z0-9._-]*`, so it can start with neither `-` (option
injection) nor `.`.

**The executed bytes are the keyed bytes.** The rendered front is held in
memory as part of the plan, and its SHA-256 is part of the package's key
(§6). The executor runs its commands from that in-memory buffer, line by
line, through `sh -c` or `cmd /C`, as it runs committed fronts today. No
on-disk copy is ever executed. `render` and debug output may write a copy to
a per-run directory created with mode 0700 outside the checkout. That copy
is informational only. The package directory stays the working directory,
exactly as today. The rendered front is never committed and never written
into the checkout.

`build-tool render <package> [--host linux|darwin|windows]` prints exactly
those bytes, so reading the build logic of a package stays one command away.

Windows is not a separate file to maintain. A rule renders both shells. A
rule that cannot express a Windows build says so explicitly with
`hosts: linux darwin`, instead of a stale `BUILD_windows` drifting silently.
Such a package is still discovered and validated on every platform's run;
only its execution is skipped, as §4.3 describes.

## 6. Selection and keys

**Keys.** A package's key MUST include all three of:

- the SHA-256 of its exact rendered front for the host (§5.4);
- the **rule identity** (§3.3), and with it every toolchain identity and
  scanner identity the rule declares; and
- the **renderer identity**: the digest of the build tool's renderer,
  escaper and base tool set. It is computed at runtime, as the profile
  identity is in build-tool-package-inputs.md §8.2, and never pinned.

The rendered bytes alone are not enough. A version bump in `mise.toml`
changes no rendered byte, and the §4.3 probe never runs on a cache hit.
Only the rule identity in the key makes a bump miss every cache path. Those
paths include the ledger and the Go tool's `NeedsBuild` fallback.

**Selection.** A package is selected as changed, with normal dependent
propagation, if any of these changes:

- its rule, an overlay, a rule it `use`s, one of its scanners, the defaults
  table, or the version of a tool its rule declares (in `mise.toml` or
  `toolchain-pins.json`);
- the renderer. Diff mode computes the renderer identity at base and at
  head; if they differ, every package whose front it renders is selected.
  Where the base identity cannot be computed, any change under the build
  tool's own module selects every rendered package.

`build-tool rules impact <rule | tool>` lists the affected packages, so the
blast radius of an upgrade is visible before the PR is opened. The PR check
prints the same list in its summary.

That is the deliberate cost of principle 3. A Python upgrade selects every
Python package. Today the same cost is paid a day later, in the daily full
build, without a PR to attach the failures to.

**Staging a large upgrade.** When one PR cannot fix everything an upgrade
breaks, the upgrade can be staged inside this model, without extra
machinery: add a temporary rule variant (`python_library_next`, using a
second pinned tool name such as `python_next`), move packages to it through
their logs in batches, then flip the default and delete the variant. Each
step is an ordinary, changelogged rule or log change.

## 7. Discovery

Today a package exists because a BUILD file exists. After migration, a
package exists if either:

- a tracked manifest that a rule's `detect` clause recognizes sits in its
  directory under a language root (for example a `*.cabal` file for
  `haskell_library`); or
- a tracked log in its directory binds `@recipe:rule`.

The canonical root and graph key still come from the tool's own traversal,
never from log content (build-tool-package-inputs.md §17). The following are
rules, and they MUST be conformance cases that pass before phase 5:

- **Only tracked files count.** Untracked manifests do not create packages.
- **Excluded locations.** A language root is never a package, even though
  some hold manifests (`code/packages/rust/Cargo.toml`,
  `code/packages/python/pyproject.toml`, `code/packages/ruby/Gemfile`).
  Nothing under a `tests/fixtures`, `testdata` or `fixtures` directory is a
  package. At least 22 tracked fixture manifests exist today, some shaped like real
  package paths.
- **No nesting.** Here a *manifest* means a file that a `detect` clause for
  that language root recognizes. Such a manifest inside another package's
  directory is an error (`BUILD_RULES_NESTED_PACKAGE`), not a new package,
  so it cannot carve files out of its parent's inputs. Other languages'
  manifests nested in a package stay ordinary inputs of that package. Native
  extensions are the common case today, for example the Rust crate in
  `code/packages/ruby/bitset_native/ext/bitset_native/Cargo.toml`.
- **No ambiguity.** If more than one `detect` clause matches one directory,
  that is an error unless the package's log names its rule.
- **No silent disappearance.** Discovery runs on base and head. A package
  present at base and gone at head must meet the removal conditions below;
  otherwise the run refuses (`BUILD_RULES_PACKAGE_VANISHED`). This catches a
  `detect` or `defaults.json` change that quietly drops packages.

**One carrier.** A BUILD front means any variant: `BUILD`, `BUILD_windows`,
`BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux`, and Kiln overlays.

A package is *bound* to a rule by an explicit `@recipe:rule` key, or by a
`defaults.json` entry for its language and kind. Which of the two carriers
actually runs depends on its language's **migration state**. Each language's
state is recorded in `code/kiln/rules/migration.json`, a changelogged file
covered by CODEOWNERS. A language is in exactly one of these states:

- **`committed` (the default).** Committed fronts are the only carrier that
  runs. Rule bindings, `@recipe:` keys and defaults are render-only: the
  parity job and `render` use them, and nothing executes them. A package
  with an explicit `@recipe:rule` key but no committed front is an error.
- **`rendered`.** Rendered fronts are the only carrier that runs. Any BUILD
  front anywhere under that language's roots is an error, tracked or
  untracked, on every platform's validation. A front cannot survive by
  deleting the manifest beside it or by moving into a subdirectory.

A language moves from `committed` to `rendered` in the same change that
deletes its committed fronts (§10 step 5). A change that moves a language
back to `committed` is refused unless, after the change, every discovered
package of the language has a tracked BUILD front. A hand-written BUILD can never come back on
its own.

**Removal.** build-tool-package-inputs.md §4.7 defines package removal by
BUILD fronts. For a migrated language, "has a BUILD front of any variant"
reads "is discovered", on base and head. That spec is amended when the first
language migrates.

## 8. Security

**What a rendered front is allowed to do.** Until native `kiln 1` execution
runs a package, a rendered front runs exactly as a committed BUILD runs
today, on every host, Linux included:

- each line goes through `sh -c` or `cmd /C`;
- the full host environment is inherited;
- the network is available throughout;
- there is no fetch/build/test split; and
- there is no sandbox.

KILN00's `pass` allowlist, fetch-only network and KILN05 isolation apply only
to packages executed natively, and only on hosts where that is qualified
(Linux/amd64 today).

This document does not make a rendered front safer to run than the BUILD it
replaces. What it changes is where the commands come from, how they are
keyed, and how visible a change to them is. Review must therefore treat every
command as running with today's full authority.

- **Rules, scanners, toolchain files and the defaults table are executable
  authority, and so are the version files and the renderer.** CODEOWNERS
  covers `code/kiln/rules/` (including `defaults.json` and
  `migration.json`), `code/kiln/scanners/`, `code/kiln/toolchains/`,
  `mise.toml`, `code/specs/data/toolchain-pins.json`, and the renderer's
  source in the Go build tool.
- **Recipe changes are executable too, and must be visible as commands.** A
  reviewer should review commands, not JSON in a directory named
  `CHANGELOG.d`. So the PR check:
  - prints, per host, the diff of the rendered front for every package whose
    rendering changed;
  - flags every test phase that became empty or shorter; and
  - lists every rule whose identity changed, with its impact count (§6).
- **Expansion is pure; inputs are captured once.** No I/O in rules (§3.4).
  Rule-side inputs are tracked, read without following links, and captured
  once (§3.5). Names follow a grammar (§3.1). Words are escaped or refused
  (§5.4). The executed bytes are the keyed bytes (§5.4).
- **Scanner results fail closed.** A dependency that resolves outside the
  repository, or to a directory that is not a discovered package, refuses
  the package; it is never dropped. Dependencies resolve by path, never by a
  name the manifest declares. "Reads only its named manifest" is enforced
  only where a scanner runs sandboxed. Elsewhere it is a property of
  reviewed scanner code (§12).
- **Workflows read versions safely.** The composite action of §4.2:
  - validates each version against `^[0-9A-Za-z.+-]{1,64}$`;
  - passes versions to scripts through `env:`, never through `${{ }}` inside
    `run:`.

  `toolchain_pins.py` checks both.
- **Logs keep their guarantees.** `@recipe:` keys inherit every rule of
  build-tool-package-inputs.md:
  - tracked shards only;
  - content-addressed names;
  - no deletion outside package removal;
  - conflicts refuse;
  - global validation on every run.

## 9. Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Rule changelog | a rule or overlay file changes without a new shard in that rule's `CHANGELOG.d/` | edit a rule with no shard |
| Toolchain changelog | a version in `mise.toml` or `toolchain-pins.json` changes without a new shard in `code/kiln/toolchains/CHANGELOG.d/` | bump a version with no shard |
| No literal versions (phase 4) | a workflow carries a toolchain version literal outside the listed deviations, or interpolates one into `run:` | add `python-version: '3.13.17'` to a workflow |
| Rule purity | a rule file uses I/O, environment or recursion | a fixture rule that reads `$HOME` |
| Name grammar | a rule, scanner or tool name falls outside §3.1's grammar | `@recipe:rule` naming `../x/evil` |
| Unsafe words | a rendered word contains NUL, CR or LF, or a Windows-unsafe character | a parameter containing a newline; one containing `%PATH%` |
| One carrier | a committed-state package has a `@recipe:rule` key but no front; any front exists under a `rendered` language; a state moves back without restoring fronts | commit a `BUILD` into a migrated Haskell package; add one in a subdirectory with no manifest; delete a manifest and keep its `BUILD`; add `@recipe:rule` to a `committed`-language package with no front; move a language back to `committed` without its fronts |
| Discovery | a nested, ambiguous, fixture or vanished package is accepted | a manifest inside another package; a `detect` change that drops a package |
| Undeclared tool | an expansion invokes a tool its rule does not declare | a fixture rule that runs `cabal` but declares only `ghc` |
| Tool mismatch | the resolved tool is missing or its version differs from the toolchain identity | run with an older `ghc` on `PATH`; run with none |
| Renderer in key | a renderer-only change leaves any package key unchanged | change only the escaper; every package's cache path must miss |
| Executed bytes | anything other than the keyed in-memory buffer is executed | rewrite the `render` copy during a parallel step; the run must be unaffected |
| Toolchain in key | a toolchain-only bump leaves any bound package's key unchanged | change only `python` in `mise.toml`; every Python package's cache path must miss |
| Version selectors | a per-package selector or `+toolchain` word is accepted | add `rust-toolchain.toml` to a Rust package; use `cargo +1.80 test` in an extend |

## 10. Migration, one language at a time

For each language:

1. **Write the rule unit(s)** for the language's common BUILD shapes, with
   README, changelog and vectors.
2. **Convert cross-package front invocations.** Some packages run another
   package's BUILD front directly (`pkgmeta.ScanBuildFrontReferences` and
   validator V3 track them). Each such invocation into or out of the
   language becomes a graph dependency first. Otherwise, once fronts are
   rendered, the call either breaks or runs a stale committed stand-in, and
   the selection edge is lost.
3. **Generate the exceptions.** A one-time tool compares each committed BUILD
   with the rule's rendering and writes the `@recipe:` keys that express the
   difference as a genesis log shard. Anything it cannot express is reported
   for a person to handle.
4. **Prove equivalence.** A required parity job renders every package of the
   language on every host and compares the result with the committed BUILD
   fronts. Normalization removes only whole comment lines and blank lines;
   whitespace inside lines is significant, because quoting, heredocs and
   line continuations make it so. The two must match, or the difference must
   be listed in a reviewed, shrinking exceptions file. Each listed
   difference must be shown either not to change what runs (a reordered but
   independent dependency install, for example) or to be an intended fix.
   Dropping a tool-missing skip clause (§4.3) is an intended fix: parity
   MUST NOT require keeping one.
5. **Delete the committed BUILD fronts** for that language in one change,
   once parity is green. The same change moves the language to `rendered`
   in `migration.json` (§7). From then on the one-carrier guard (§9)
   applies.

**Pilot: Haskell.** 220 packages, 24 distinct BUILD bodies, so a handful of
rule parameters should cover them all. Then the most templated languages
first: Elixir (60 bodies), Ruby (90), Go (101). Python follows once its
scanner computes `PYTHONPATH` (its bodies differ mostly in that chain). C#
and F# come last: 211 of 212 and 210 of 211 BUILD bodies there are unique,
and that needs a closer look before any rule is written.

**The ports stay frozen** on their v1 fixtures and their committed-BUILD view
of the world (KILN00 §16). Only the Go tool, which drives CI, renders BUILD
fronts.

## 11. Rollout

| Phase | What lands | Acceptance evidence |
|---|---|---|
| **0** | This specification | Review |
| **1: Toolchains connected** | Toolchain identities. Every package's key and selection bind every toolchain it uses (a bridge before rules exist). The §4.3 version probe runs for every toolchain bound this way, with `TOOL_MISMATCH` on a missing or different tool. Until a package's committed BUILD loses its skip clause, a pass from that BUILD is never cacheable. Skip clauses are detected by a documented pattern set with conformance cases: `command -v`, `which`, `type` and `hash` guards whose else-branch exits 0, and `|| exit 0` / `|| true` after a tool probe. That means both tools of a two-tool language (ghc and cabal, python and uv), plus the extra toolchains the Go tool already reads per package (`parseExtraToolchains`). `code/kiln/toolchains/` unit and its changelog guard. | A PR that changes only `python` in `mise.toml` selects every Python package (not just Kiln's tests), and its summary lists them. Every bound cache path misses. A leg with the old or no Python fails rather than passing. |
| **2: Rule units** | Rule-unit layout, identity, purity checker and changelog guard. `library-rules/*.star` migrated into units. `rules impact` and `render`. | Golden vectors for every rule; negative controls for every §9 guard. |
| **3: Scanners** | Manifest scanners for the pilot language, with vectors. | Scanner output equals today's `# build-tool: deps=` headers for every pilot package. |
| **4: Workflows read versions** | The composite action that reads `mise.toml`; workflows stop carrying literal versions. | `toolchain_pins.py` reports zero literals outside the deviations list. |
| **5: Haskell pilot** | Discovery conformance cases (§7), version probe and declared-tool `PATH` (§4.3), rendered-front diff in the PR check (§8). Then the Haskell rule unit, exception generator, parity job, and deletion of Haskell's committed BUILD fronts. | Parity green on Linux, macOS and Windows; Haskell CI green after deletion; `render` output matches the deleted files. |
| **6: Remaining languages** | One language per wave, in the order of §10. | Same evidence per language. |

Phase 1 is independent of everything else. Together with its probe and the
non-cacheable skip rule, it fixes the "an upgrade tests nothing" problem
before any rule exists, so it should land first.

## 12. Non-claims and open items

- Rendered fronts carry today's full legacy authority on every host:
  environment, network, no sandbox (§8). Nothing here narrows that before
  native Kiln execution.
- Scanner confinement ("reads only its manifest") is enforced only where
  scanners run sandboxed. Elsewhere it rests on scanner code review.
- Phase 1 runs committed BUILDs, which can set any variable or call any
  binary. Its probe catches accidental toolchain drift, not a determined
  BUILD.
- The declared-tool `PATH` (§4.3) stops accidental use of undeclared tools.
  It does not stop a command from invoking a binary by absolute path; only
  a sandbox does that.
- The key covers the rendered bytes, rule text and tool versions. It does
  not cover the full closure of what a tool does at run time (for example,
  packages that a toolchain downloads). Lockfiles and `fetch` pinning
  (KILN00) cover that separately.
- Selecting every bound package on a toolchain upgrade is intentionally
  expensive. Whether the macOS and Windows legs should also run in full on
  an upgrade PR is a CI-cost decision for phase 1, not settled here.
- The `@recipe:extend` key gives packages an escape hatch. Wide use is a
  sign that the rule is missing a parameter, and the rule should grow one.
  The phase 2 report counts its use per rule.

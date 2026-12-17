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
in favour of names only, so a BUILD cannot name an arbitrary file.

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

1. the rule file's exact bytes;
2. the identity of every rule it `use`s, recursively (cycles are an error);
3. for every tool it declares in `tools:`, the **toolchain identity** (§4);
4. for every scanner it invokes in `deps: scan ...`, the scanner's identity
   (its pinned binary or source digest, §5.2).

So a rule's identity changes when its text changes, when a rule it builds on
changes, or when one of its tools is upgraded. Documentation and changelog
files are not part of the identity: editing the README rebuilds nothing.

### 3.4 What a rule may do

Rules use KILN00 §6.3's tier-2 language: parameters, `if` on parameters,
pure functions, `use`. No I/O, no environment reads, no unbounded
computation. Anything that needs to look at the world (which packages a
manifest depends on) is a scanner tool (§5.2), run as a step and keyed like
any other input. This keeps a rule's expansion a pure function of its
inputs, which is what makes the identity in §3.3 meaningful.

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

### 5.4 Rendering and running

At build time the tool:

1. replays the package's log (inputs and recipe namespaces);
2. resolves its rule and the rule's identity;
3. runs the rule's scanners to get dependencies;
4. expands the rule with the package's parameters and extensions; and
5. renders the result as the BUILD front for the current host (`BUILD` or
   `BUILD_windows` today; a `kiln 1` BUILD when native Kiln execution
   arrives).

The rendered BUILD is written to a tool-private directory **outside the
checkout** and executed from there, with the package directory as its working
directory exactly as today. It is never committed. `build-tool render <package>
[--host linux|darwin|windows]` prints exactly what would run, so reading the
build logic of a package stays one command away.

Windows is not a separate file to maintain. A rule renders both shells, and
a rule that cannot express a Windows build says so explicitly
(`hosts: linux darwin`) instead of a stale `BUILD_windows` drifting silently.

## 6. Selection and keys

- A package's key includes its **rule identity** (§3.3), and therefore the
  identities of its tools.
- A changed rule file, a rule it `use`s, a scanner, the defaults table, or a
  toolchain version in `mise.toml` or `toolchain-pins.json` selects **every
  package bound to an affected rule**, as changed, with normal dependent
  propagation.
- `build-tool rules impact <rule | tool>` lists those packages, so the blast
  radius of an upgrade is visible before the PR is opened. The PR check prints
  the same list in its summary.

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

Today a package exists because a BUILD file exists. After migration a
package exists because its directory has a manifest that a rule's `detect`
clause recognizes (for example a `*.cabal` file for `haskell_library`), or a
log with an `@recipe:rule` key. The canonical root and graph key still come
from the tool's own traversal, never from log content
(build-tool-package-inputs.md §17).

During migration a package may have exactly one carrier: a committed BUILD
front, or a rule binding. Both at once is a validator error once its
language has migrated, so a stale committed BUILD can never run in place of
the rendered one.

## 8. Security

- **Rules are executable authority.** A rule's expanded commands run in
  every bound package's build. Rule changes are therefore reviewed like
  code: the PR check lists every rule whose identity changed and the number
  of packages each affects (§6).
- **Expansion is pure.** Tier-2 rules have no I/O and no environment reads
  (§3.4). Scanners are pinned tools that read only their named manifest,
  under bounded, strict parsing, and are keyed by identity.
- **Environment.** Only KILN00's `pass` allowlist reaches a build step;
  `fetch` receives none, as KILN00 already requires.
- **Generated files never land in the checkout.** Rendering writes only to a
  tool-private directory outside the checkout.
- **Isolation is per host as qualified.** The KILN05 sandbox is qualified on
  Linux/amd64 only. Nothing in this document implies sandboxing elsewhere;
  other hosts run generated BUILD fronts with exactly today's legacy
  isolation until qualified.
- **Logs keep their guarantees.** `@recipe:` keys inherit every rule of
  build-tool-package-inputs.md: tracked shards only, content-addressed
  names, no deletion outside package removal, conflicts refuse, global
  validation on every run.

## 9. Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Rule changelog | a `.rule` file changes without a new shard in that rule's `CHANGELOG.d/` | edit a rule with no shard |
| Toolchain changelog | a version in `mise.toml` or `toolchain-pins.json` changes without a new shard in `code/kiln/toolchains/CHANGELOG.d/` | bump a version with no shard |
| No literal versions (phase 4) | a workflow carries a toolchain version literal outside the listed deviations | add `python-version: '3.13.17'` to a workflow |
| Rule purity | a rule file uses I/O, environment or recursion | a fixture rule that reads `$HOME` |
| One carrier | a migrated-language package has both a committed BUILD front and a rule binding | commit a `BUILD` into a migrated Haskell package |
| Upgrade selects users | a toolchain bump's PR selects fewer packages than `rules impact` lists | bump `ghc` and drop the Haskell rule's tool declaration |

## 10. Migration, one language at a time

For each language:

1. **Write the rule unit(s)** for the language's common BUILD shapes, with
   README, changelog and vectors.
2. **Generate the exceptions.** A one-time tool compares each committed BUILD
   with the rule's rendering and writes the `@recipe:` keys that express the
   difference as a genesis log shard. Anything it cannot express is reported
   for a person to handle.
3. **Prove equivalence.** A required parity job renders every package of the
   language on every host and compares the result with the committed BUILD
   fronts, after normalizing comments and whitespace. It must match, or the
   difference must be listed in a reviewed, shrinking exceptions file. Each
   listed difference must be shown not to change what runs, for example a
   reordered but independent dependency install.
4. **Delete the committed BUILD fronts** for that language in one change,
   once parity is green. From then on the one-carrier guard (§9) applies.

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
| **1: Toolchains connected** | Toolchain identities; every package's key and selection bind the identity of its language's toolchain through the current BUILD language (a bridge before rules exist). `code/kiln/toolchains/` unit and its changelog guard. | A PR that changes only `python` in `mise.toml` selects every Python package (not just Kiln's tests), and its summary lists them. |
| **2: Rule units** | Rule-unit layout, identity, purity checker and changelog guard. `library-rules/*.star` migrated into units. `rules impact` and `render`. | Golden vectors for every rule; negative controls for every §9 guard. |
| **3: Scanners** | Manifest scanners for the pilot language, with vectors. | Scanner output equals today's `# build-tool: deps=` headers for every pilot package. |
| **4: Workflows read versions** | The composite action that reads `mise.toml`; workflows stop carrying literal versions. | `toolchain_pins.py` reports zero literals outside the deviations list. |
| **5: Haskell pilot** | Haskell rule unit, exception generator, parity job, then deletion of Haskell's committed BUILD fronts. | Parity green on Linux, macOS and Windows; Haskell CI green after deletion; `render` output matches the deleted files. |
| **6: Remaining languages** | One language per wave, in the order of §10. | Same evidence per language. |

Phase 1 is independent of everything else and fixes the "an upgrade tests
nothing" problem on its own, so it should land first.

## 12. Non-claims and open items

- Rule identity covers rule text and tool versions, not the full closure of
  what a tool does at run time (for example, packages that a toolchain
  downloads). Lockfiles and `fetch` pinning (KILN00) cover that separately.
- Selecting every bound package on a toolchain upgrade is intentionally
  expensive. Whether the macOS and Windows legs should also run in full on
  an upgrade PR is a CI-cost decision for phase 1, not settled here.
- The `@recipe:extend` key gives packages an escape hatch. If it is used
  widely, that is a sign the rule is missing a parameter, and the rule
  should grow one. The phase 2 report counts its use per rule.
- Discovery from manifests (§7) needs its own conformance cases before any
  language migrates.

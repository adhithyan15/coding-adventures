# Build Tool Package Inputs — each package owns its inputs; build tools know languages, not this repository

**Status:** Draft for review. Nothing in this document is active until the
phase that activates it (§13) lands.

**Covers:** #20786 (sites own their authored inputs), #20787 (remove the
registry-fingerprint fan-out), #20889 (the products site). Parent tracker:
#20784.

**Supersedes:** the scope of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md). That draft defined a
closed, two-row table of site declarations. This document replaces the table
with a general package-owned declaration. It keeps that draft's strict JSON
admission rules (§4 there) and its race-safe, no-link read protocol (§9
there) by reference, with the `SITE_INPUT_*` codes renamed as listed in §12.

**Amends, on activation:**
[`build-tool-conformance.md`](build-tool-conformance.md) §5 "Language
source-input registry v1" and "Repository source-input boundary v1";
[`build-plan-v2.md`](build-plan-v2.md) (the reserved `site_input_policy`
member generalizes, §9); [`KILN03-legacy-keys.md`](KILN03-legacy-keys.md)
§3.3 item 2 (Kiln legacy keys read declarations instead of the central
boundary file, §14).

**Aligns with:** [`KILN00-kiln-build-system.md`](KILN00-kiln-build-system.md)
§6.2 (the `inputs` / `test-inputs` / `reads` fields) and §16 (the educational
ports are frozen at the legacy level).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are used as in
RFC 2119.

---

## 1. The problem, measured

The repository has about sixteen build tools, one per language
(`code/programs/*/build-tool*`). They were written to become real build tools
that other people could adopt. Today every one of them carries a copy of
*facts about this repository*:

- **`code/specs/fixtures/build-tool-v1/language-source-input-registry.json`**
  mixes two different kinds of knowledge. Most of it is generic ("a `.swift`
  file is Swift source"; "`Package.swift` at the package root is an input").
  But its `package_exact_inputs` rows name exact repository paths: every blog
  post under `code/sites/blog` (63 paths), every product payload under
  `code/sites/products` (112 paths), the landing page (5) and one Rust crate
  (2).
- **`code/specs/fixtures/build-tool-v1/repository-source-input-boundary.json`**
  is *entirely* about this repository: 47 rows naming 514 consuming package
  roots. One row says that 18 named Python packages read
  `code/packages/python/pyproject.toml`; another says that 306 named
  TypeScript packages read `code/packages/typescript/tsconfig.base.json`.

Both files are compiled into the build tools as generated source, and their
SHA-256 digests are written as literals into production code, tests and
conformance cases. At the time of writing, the current registry digest
appears in **28 files across 16 directories**: 11 conformance cases and 17
files inside the build tools. A blog post path appears in 11 files under
`code/programs` and `code/specs/fixtures`.

The Go build tool, which drives CI, has the same problem in another form:
roughly 6,000 lines of hand-written tables of repository paths
(`repository_inputs.go`, `products_docs_input.go`, `external_inputs.go`,
`board_vm_bluetooth_optional_inputs.go`,
`warrant_grammar_reader_inputs.go`).

**Consequences.**

- Blog post PR #21200 had to edit **24 files across 10 build tools**.
- Python test-port wave PR #20769 edited the Swift and C# build tools because
  one Python package stopped using `uv`.
- In the 30 days before this draft, **78 of the 86** commits that touched
  `code/programs/swift/build-tool` had titles that do not mention the build
  tool at all: blog posts, product pages, language test ports.
- `ci.yml` treats Swift, C#, F#, OCaml and Rust as platform-sensitive. A
  change to one of those build tools therefore adds the **macOS leg**, which
  re-runs the whole affected build on a Mac runner. Unrelated content changes
  were spending Mac time.
- Every such PR also edits the same handful of shared files, so concurrent
  PRs conflict on them. That is the same "one hot file" problem that
  `lessons.d/` and `CHANGELOG.d/` were sharded to fix.

None of this was a deliberate choice against Kiln. The central registry
landed on 2026-08-31, two and a half months before KILN00 was accepted. Kiln's
design (KILN00 §6.2: each package declares its own `inputs` and `reads`;
KILN07: authored shards rather than central registries) was never connected
back to the build tools' source selection. This document makes that
connection.

## 2. Principles

1. **A build tool knows languages, never this repository.** Production source
   of a build tool MUST NOT contain a path into this repository's package
   tree. "`.py` is Python" belongs in the tool. "`code/sites/blog/data/x.md` is
   an input" does not. §10.1 makes this a checked rule.
2. **Each package owns its inputs.** Anything a package reads beyond what its
   language implies is declared *by that package*, in a file inside that
   package. There is no global list of consumers.
3. **Shards, not a hot file.** A declaration is one small file per package.
   Adding a package, a post or a fixture consumer edits only the package
   concerned. Two unrelated PRs never touch the same declaration.
4. **Patterns, so content does not need registering.** A declaration MAY name
   a bounded pattern (`data/**`). Adding a blog post adds files that the
   pattern already covers, and edits nothing else.
5. **Fail closed.** A malformed declaration, a pattern that matches nothing,
   an escaping path, a link, an unreadable base revision or an unavailable
   change source never quietly selects less. It refuses, or selects more.
6. **The ports are frozen unless they choose to move.** KILN00 §16 already
   freezes the educational ports at the legacy level. That freeze applies to
   repository facts too: from phase 1 (§13) no repository change edits a port.

## 3. Three kinds of knowledge, three homes

| Knowledge | Example | Home | Changes when |
|---|---|---|---|
| **Language profile** (generic) | `.rs` is Rust source; `Cargo.toml` at the root is an input; `node_modules` is generated | Compiled into each tool from one canonical neutral file (§11) | A language's rules change. Rare. |
| **Toolchain-derived inputs** (generic rule, per-package result) | the file a `tsconfig.json` `extends`; a Starlark `load()` target; the Cargo workspace manifest above a crate | Computed by the tool from the package's own files (§6) | The package's own manifest changes |
| **Package declaration** (repository fact) | the blog reads `data/**`; `rust/game-clock` reads `code/specs/fixtures/game-clock-v1/cases.json` | `build-inputs.json` inside that package (§4) | That package's inputs change |

Nothing else exists. In particular there is no fourth, central home for
repository facts. The v1 registry rows and boundary rows are migrated into
the second and third rows of this table (§13, phase 3), then retired.

## 4. The declaration

### 4.1 Carrier

A package declares its inputs in a file named exactly **`build-inputs.json`**
directly in its package root. A package with nothing beyond its language
profile and derived inputs has no such file. Absence is valid and means "no
declared inputs".

`build-inputs.json` becomes a universal root-only input, beside
`required_capabilities.json`, in the language profile's
`universal_inputs.root_exact_basenames`. Its bytes are therefore part of the
package's source hash in every language and every collection mode. Editing a
declaration is a source edit to that package, and it selects and re-hashes
that package. This is how the design satisfies #20787's warning that
"reading mutable policy dynamically" is not automatically acceptable. A
declaration is not global policy read on the side. It is one of the
package's own hashed inputs, with the same cache semantics as `Cargo.toml`.

Why a new file rather than `package.json` (as the superseded draft used) or a
`# build-tool:` BUILD header comment:

- It has to be language-neutral. Python, Rust, Haskell, Lua and Starlark
  packages need declarations too.
- It needs strict, comment-free parsing with bounded size (§4.3). A BUILD
  comment line would need a second, ad-hoc grammar inside a shell file.
- A package's existing manifest belongs to its ecosystem's tooling. Members
  added to it can be rewritten or rejected by that tooling.

### 4.2 Shape

```json
{
  "version": 1,
  "inputs": [
    { "pattern": "data/**", "why": "Forme renders every Markdown post and identity sidecar under data/." }
  ],
  "reads": [],
  "test-reads": [
    { "pattern": "code/sites/data/ci-time-series.json", "why": "The release benchmark test compares against the CI time series." }
  ]
}
```

The top level is a **closed** object.

| Member | Required | Type | Meaning |
|---|---|---|---|
| `version` | yes | integer token | Declaration format version. Only `1` is supported. |
| `source-profile` | no | string | Names a language profile for a package that discovery classifies as `unknown` (§4.4). |
| `inputs` | no (default `[]`) | array of entries | Extra files **inside** the package, as package-relative patterns. |
| `reads` | no (default `[]`) | array of entries | Files **outside** the package that affect what the package builds, as repository-relative patterns. |
| `test-reads` | no (default `[]`) | array of entries | Files outside the package that only its tests read (§7.2). |

Each **entry** is a closed object with exactly two members:

| Member | Type | Meaning |
|---|---|---|
| `pattern` | string | A portable pattern (§5). |
| `why` | string, 1–512 bytes after decoding | A plain-language reason, shown when the entry selects the package. Literate programming applies to declarations too. |

Rules:

- Any other member, a missing required member, or a wrong JSON type is
  `BUILD_INPUTS_SCHEMA`.
- Within each array, entries MUST be strictly ascending by the UTF-8 bytes of
  `pattern`, which also forbids duplicates. This keeps diffs minimal and
  merges trivial.
- At most **256 entries** in total across the three arrays.
- The names `inputs`, `test-inputs` and `reads` follow KILN00 §6.2 so that a
  future Kiln translator maps a declaration one-to-one (§14). KILN00 has
  `test-inputs` for in-package test files. This format has no in-package
  test split in v1: every in-package input affects the package hash.
  `test-reads` is new here, and §14 proposes adding it to KILN00.

### 4.3 Admission

The file is admitted under the strict JSON rules of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §4: well-formed UTF-8
with no byte-order mark; exactly one RFC 8259 object; depth limit 64; no
duplicate member names; only the standard escapes; no lone surrogates;
integer tokens without fraction, exponent or sign. The raw-byte bound for
the whole file is **65,536 bytes**. It is read with the no-link, race-safe
protocol of that document's §9, so a symbolic link, reparse point, FIFO or
directory named `build-inputs.json` is refused rather than followed.

The file is parsed as data and never evaluated.

### 4.4 `source-profile` for `unknown` packages

Discovery classifies a package as `unknown` when it does not sit under
`code/packages/<language>` or `code/programs/<language>`. The repository's
sites (`code/sites/*`) are the current cases. Today the hasher treats an
`unknown` package as TypeScript only if a central `package_exact_inputs`
row names it. That is another repository fact inside the tool.

With this contract:

- A package discovered as `unknown` MAY carry `"source-profile": "<lang>"`,
  where `<lang>` is a language identifier in the tool's profile. Its
  ordinary inputs are then selected by that profile.
- An `unknown` package without `source-profile` keeps today's behaviour: it
  is refused before traversal (`BUILD_INPUTS_PROFILE_REQUIRED`).
- `source-profile` on a package whose discovery language is *not* `unknown`
  is `BUILD_INPUTS_SCHEMA`. A declaration cannot re-label a real package.
- Graph keys do not change. `unknown/blog` stays `unknown/blog` (#20786
  explicitly does not require renaming).

### 4.5 Worked examples

**Blog** (`code/sites/blog/build-inputs.json`), replacing the 63-path
`typescript-blog-authored-inputs` row:

```json
{
  "version": 1,
  "source-profile": "typescript",
  "inputs": [
    { "pattern": "data/**", "why": "Forme renders every post, asset and persisted-identity sidecar under data/." }
  ]
}
```

A new post is two new files under `data/`. The pattern already covers them.
Nothing else changes.

**Landing page** (`code/sites/landing-page/build-inputs.json`):

```json
{
  "version": 1,
  "source-profile": "typescript",
  "inputs": [
    { "pattern": "data/**", "why": "The landing document, its image and their identity sidecars." },
    { "pattern": "landing.css", "why": "The landing renderer reads this stylesheet directly." }
  ],
  "reads": [
    { "pattern": "code/sites/data/portfolio-stats.json", "why": "The render stage prints the portfolio statistics." }
  ]
}
```

**Products site** (#20889), replacing the 112-path registry row and the
368-line `products_docs_input.go`:

```json
{
  "version": 1,
  "source-profile": "typescript",
  "inputs": [
    { "pattern": "data/**", "why": "Product payloads, page JSON, the wayback collection and their sidecars." },
    { "pattern": "products.css", "why": "The products stylesheet." }
  ],
  "test-reads": [
    { "pattern": "code/sites/*/deploy.github-pages.json", "why": "The Built with Forme page describes each site's deployment." },
    { "pattern": "code/sites/*/forme.config.ts", "why": "The Built with Forme page reads each site's Forme configuration." },
    { "pattern": "code/sites/data/*.json", "why": "Prose pages print the generated portfolio statistics." },
    { "pattern": "code/specs/FM0?-*.md", "why": "Documentation pages render the Forme specifications." }
  ]
}
```

(Abbreviated. The phase-3 generator produces the exact current set; see
§13.) The products role is `test-reads` because today's Go table selects
the site without selecting its dependents (§7.2). Phase 3 preserves that
behaviour exactly. Changing it is a separate, reviewed decision.

**A Rust crate that reads a neutral corpus**
(`code/packages/rust/game-clock/build-inputs.json`), replacing boundary row
`repository-rust-game-clock-inputs`:

```json
{
  "version": 1,
  "reads": [
    { "pattern": "code/specs/fixtures/game-clock-v1/cases.json", "why": "Conformance tests include the GAME10 v1 cases." },
    { "pattern": "code/specs/game-clock.warrant", "why": "Tests include the exact Warrant model." }
  ]
}
```

(`.cargo/config.toml` and the workspace `Cargo.toml` are derived, §6.)

**A Python uv workspace member**
(`code/packages/python/clock/build-inputs.json`), replacing that package's
membership in boundary row `python-uv-workspace-manifest`:

```json
{
  "version": 1,
  "reads": [
    { "pattern": "code/packages/python/pyproject.toml", "why": "This package's BUILD runs project-aware uv, which reads the workspace manifest." }
  ]
}
```

When a package moves off `uv`, the same PR deletes this file. Only that
package changes, and no build tool does. Compare PR #20769, which had to edit
the Swift and C# build tools for the same event.

## 5. Patterns

### 5.1 Grammar

A pattern is the portable glob of
[`build-tool-conformance.md`](build-tool-conformance.md) §5 (character
classes as defined there), plus segment wildcards:

- `?` matches one character other than `/`;
- `*` matches zero or more characters within one segment;
- `**` as a **whole segment** matches zero or more complete segments.
  `**` inside a segment (`a**b`) is `BUILD_INPUTS_PATTERN`.

The existing Go `internal/globmatch` package already implements this
`**` meaning, and the Go repository-input tables already use it
(`code/**/?*.mll`).

### 5.2 Syntax rules

A pattern MUST:

- be non-empty and at most 1,024 bytes;
- use `/` as the only separator: no `\`, NUL or other control character;
- not start with `/` (no absolute paths) or with a drive letter;
- contain no empty segment (`a//b`), no `.` segment and no `..` segment;
- contain no segment equal to `.git`, ASCII case-insensitively.

A violation is `BUILD_INPUTS_PATTERN`. Patterns are matched against raw path
bytes, with no Unicode normalization and no case folding.

### 5.3 What each array is matched against

**`inputs`** (package-relative). The pattern is matched against the
package's **ordinary candidate set**: the files that the package's normal
source walk visits. That is after generated-component pruning, after
excluding nested packages (any subdirectory with its own BUILD front), and
with links and non-regular entries skipped, all exactly as today. `inputs`
can therefore only *add* files the walk already sees but the language
profile does not select (Markdown, images, sidecars, stylesheets). It cannot
reach into `node_modules`, a nested package or a link.

**`reads` and `test-reads`** (repository-relative). The pattern is matched
against the **tracked-file set** of the invocation's checkout: the paths
that `git ls-files -z` lists from the repository root, as raw bytes. Then:

- A matched path whose working-tree entry is not a regular file (a symbolic
  link, a gitlink/submodule, a directory or anything else) is
  `BUILD_INPUTS_NOT_REGULAR`. It is never followed.
- Untracked and ignored files are never matched. A local `.env`, a
  credentials file or build output cannot become an input by accident.
- A `.git` segment cannot appear in a pattern (§5.2), and git does not track
  `.git` internals.
- If the tracked-file set cannot be obtained (git missing, not a checkout,
  any non-zero exit), every declaration that has a non-empty `reads` or
  `test-reads` is refused with `BUILD_INPUTS_TRACKED_SET_UNAVAILABLE`. It is
  never treated as empty.

A `reads` pattern MAY match files inside another package. This is
deliberate: `typescript/visicalc-deno` legitimately reads
`code/programs/typescript/visicalc-html/index.html`. Such a read does not
create a dependency edge. It only adds those exact files to the reader's
inputs.

### 5.4 Every pattern must match

A pattern that matches **zero** files is `BUILD_INPUTS_EMPTY_MATCH`. That
catches typos, renames and deleted fixtures at the moment they happen,
instead of leaving a declaration that silently selects nothing. (During
change *selection*, §7.1 still treats a deletion of a declared file as a
change, because it matches against the base revision too.)

### 5.5 Bounds

- At most **100,000** distinct files matched by one package's three arrays
  combined (`BUILD_INPUTS_TOO_MANY_MATCHES`). The broadest current consumer,
  the Mosaic repository walk, matches well under this. The bound exists to
  make a runaway pattern fail loudly, not to ration CI.
- Broad patterns are allowed (`code/**/?*.mll`). Their cost is CI time for
  that one package, and review sees the pattern in the declaration diff.

### 5.6 Inclusion only

No array can remove anything. A declaration cannot mask a language-profile
input, a derived input or a BUILD front. Generated-component pruning and the
link rules apply before `inputs` matching and cannot be undone by it.

## 6. Toolchain-derived inputs

Some outside files are read by the *toolchain itself*, whatever the package's
BUILD commands do. Writing those as declarations would recreate the 306-row
list one file at a time. Instead the language profile carries a small set of
**derivation rules**. A rule is generic: it names toolchain behaviour, never
a repository path. Each rule produces, for each package, a set of
repository-relative files that is then treated exactly like `reads` (same
tracked-set, regular-file and every-match rules, §5.3–§5.4).

Version 2 of the profile (§11) has exactly these rules:

| Profile | Rule | Replaces (v1 rows) |
|---|---|---|
| typescript | Follow `extends` in the package-root `tsconfig.json`, transitively, for relative string values only. Each file reached is an input. A package `extends` value (one that does not start with `./` or `../`) is ignored: it resolves into `node_modules`. | `typescript-workspace-configuration` (306 roots), `typescript-program-workspace-configuration` |
| starlark (any BUILD front evaluated as Starlark) | Each `load()` target the evaluator resolves is an input. | the five `starlark-*-library-rule-consumers` rows (80 roots) |
| rust | Walking up from the package root, each tracked ancestor `.cargo/config.toml`, and each ancestor `Cargo.toml` up to and including the nearest one with a `[workspace]` table, is an input. This is Cargo's own config and workspace discovery. | `rust-cargo-target-configuration`, `rust-root-workspace-manifest` |
| haskell | If the package root has no `cabal.project`, the nearest tracked ancestor `cabal.project` is an input. This is Cabal's own project discovery. | `haskell-workspace-project` |

Parsing for derivation uses bounded, strict readers: JSON with comments and
trailing commas for `tsconfig.json`, as `tsc` accepts; TOML for the
`[workspace]` check. Both are bounded at 1 MiB and depth 64. If a derivation
cannot be completed (an unparseable `tsconfig.json`, an `extends` target that
escapes the repository or is untracked, a cycle), the package is refused with
`BUILD_INPUTS_DERIVATION`. It is never hashed without that input.

**Accepted widening.** Cargo's discovery is unconditional, so the Rust rule
applies to every crate under the workspace, including the seven crates that
the v1 rows excluded (six echo-only BUILD fronts and the standalone
`os-kernel` crate). Those seven now rebuild when the workspace `Cargo.toml`
changes. That costs a few Linux seconds and is the correct
answer to "what does cargo read".

Anything a toolchain reads only *conditionally* (because the BUILD happens
to run `uv`, `luacheck`, Cargo from another language, or a Python oracle)
is **not** derived. It is declared by the consuming package, which knows
what its BUILD runs. That applies to Python `uv` members, Lua `.luacheckrc`
consumers, the 36 C#/F#/Go/other native packages that run Cargo against
the Rust workspace (`rust-root-workspace-manifest-cross-consumers`), the
Windows Cargo launcher consumers, and every `repository-*` fixture row.

Adding a derivation rule is a language-profile change (§11). It is reviewed
like code, and it applies to every repository the tool is used in.

## 7. Selection

### 7.1 Which changed paths select a package

Given the change set (raw NUL-delimited paths, rename detection off, run from
the repository root: the change-source rules of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §11.1 apply
unchanged), a changed path `p` selects package `X` when **any** of the
following holds:

1. `p` is under `X`'s root and is selected by `X`'s language profile today
   (unchanged behaviour);
2. `p` matches one of `X`'s `inputs` patterns (package-relative);
3. `p` matches one of `X`'s `reads` or `test-reads` patterns, or is one of
   `X`'s derived inputs;
4. `p` is `X`'s `build-inputs.json` (covered by 1, since it is a universal
   root input, but stated for clarity).

Conditions 2 and 3 are evaluated against **both** the head declaration and
the base declaration of `X`. A file that a PR deletes no longer exists at
head, but the base declaration still names it, so the deletion selects its
old consumer. A declaration that a PR deletes selects its package by
condition 4.

Pattern matching for selection is purely textual on the changed path. It
does not consult the tracked set or the filesystem, so a change that
introduces an inadmissible file still selects the package, and the
subsequent hash then fails closed (as in the superseded draft's §11.1).

**Reading the base declaration.** For each package whose `build-inputs.json`
appears in the change set, the tool reads the base version with
`git show <base>:<root>/build-inputs.json` under the same admission rules.
For packages whose declaration did not change, base equals head and no read
is needed. If a base read fails for any reason other than "the file does not
exist at base", that package is selected. It is never dropped.

### 7.2 What a selection propagates to

| Matched through | The package is | Its dependents are |
|---|---|---|
| ordinary profile input, `inputs`, `reads`, derived input, `build-inputs.json` | changed | selected through the normal graph closure |
| `test-reads` only | selected as a **consumer** | not selected |

`test-reads` keeps the existing Go semantics of repository-input consumers
(`repository_inputs.go`, "selected the way a test is selected, not the way a
library is"). It exists so that a fixture edit re-runs the guard that reads
it without rebuilding the guard's 72 dependents. Prerequisites of a consumer
are still added so that a fresh runner can build it, as today.

A consumer selected only by `test-reads` that cannot be found in discovery
is an error (`BUILD_INPUTS_CONSUMER_MISSING`), matching the Go tool's
existing rule that a guard which quietly stops being scheduled looks like a
guard that passes.

### 7.3 Language filtering

A `-language X` invocation selects only packages of language `X`. For an
`unknown` package with `source-profile`, the language for this filter is its
discovery language, `unknown`, as today. The profile only chooses which
files are inputs.

## 8. Hashing and cache identity

### 8.1 The package hash

A package's source hash covers, in one domain-separated, length-framed
sequence:

1. the files its language profile selects (unchanged);
2. its `inputs` matches, as package-relative paths;
3. its `reads` and derived inputs, as repository-relative paths, framed with
   a distinct tag so that a package-relative `a/b` and a repository-relative
   `a/b` can never collide;
4. its `build-inputs.json` bytes (already in item 1 as a universal root
   input).

Each file contributes `(tag, path bytes, SHA-256 of contents)`, sorted by
`(tag, path bytes)`. Paths are framed, so a same-content rename changes the
hash.

`test-reads` matches are framed into the package's **test** identity only:
the cache key of its test step, or, for a tool that has a single build-and-
test key, that key. They are not framed into the hash that dependents see.
This is the cache counterpart of §7.2.

### 8.2 Profile identity is computed, never written down

Every persisted cache key MUST bind the **profile identity**: the SHA-256 of
the canonical bytes of the language profile compiled into that tool, plus the
declaration format version (`1`). The tool computes this identity **at
runtime** from the bytes it embeds. No source file, test or conformance case
may contain the identity as a literal (§10.1). This satisfies the part of
#20787 that matters, "changing policy cannot reuse a stale pass", without
the fan-out. When the profile changes, the computed identity changes and
every old entry misses.

**Every reuse path.** #20787 records an open question: does the Go fallback
`BuildCache.NeedsBuild(name, pkgHash, depsHash)` path (the executor path
with `affectedSet == nil`) bind policy? This contract requires that it does.
Phase 4's acceptance includes a negative-control test: change only the
embedded profile, run with no diff base, and observe a cache miss on every
cache path the tool has (§13).

## 9. Saved plans

A saved plan records decisions made under certain declarations. The reserved
schema-2 member of [`build-plan-v2.md`](build-plan-v2.md),
`site_input_policy`, is generalized on activation to `package_input_policy`:

- the profile identity (§8.2); and
- a sorted map from graph key to the SHA-256 of that package's
  `build-inputs.json` bytes, or `null` when it has none.

A consumer validates the live values before replay. Any difference means
rediscover or refuse, before any cache lookup or execution. The range
authority and working-tree rules of the superseded draft's §11.3 apply
unchanged. A schema-1 plan presented to a declaration-aware tool carries no
evidence and is recomputed. Amending `build-plan-v2.md` text is part of
phase 4, not of this document.

## 10. Guards (defence in depth)

Each guard below has a negative control: a fixture that MUST trip it. A guard
whose negative control does not fail is broken, not passing.

### 10.1 Build tools contain no repository facts

A repository check (a script under `code/scripts/`, run as a required CI
step) scans the production source of every `code/programs/*/build-tool*`.
It fails on:

- any string literal that begins with `code/packages/`, `code/programs/`,
  `code/sites/`, `code/specs/` or `code/learning/`; and
- any 64-hex-digit literal equal to the current profile identity, or to the
  frozen v1 registry or boundary digest.

Test and fixture directories of the tools are exempt only for synthetic
paths under a `testdata/`-style root. The allowlist is a reviewed file of
exact `(file, literal)` pairs, and at activation it MUST be empty for
production source. Negative control: a fixture tool source containing
`"code/sites/blog/data/x.md"`.

### 10.2 The v1 fixtures are frozen

From phase 1, `code/specs/fixtures/build-tool-v1/` is immutable. A required
check fails if any path under it changes. (The check compares against a
single tree digest held in the check itself. That one digest never changes,
because the tree never changes.) Negative control: a one-byte edit to a v1
case.

### 10.3 Undeclared reads (advisory first, then required)

Static cross-checks that catch a package which reads an outside file without
declaring it:

- **Python uv members:** each path listed in a `[tool.uv.workspace]
  members` array MUST be a package that `reads` that workspace's
  `pyproject.toml`, and vice versa.
- **BUILD fronts:** a BUILD command line containing `../` that resolves to a
  tracked file outside the package must be covered by `reads`, `test-reads`
  or a dependency edge.
- **Derived inputs:** derivation failures are already refusals (§6).

These start as advisory reports in phase 3 and become required in phase 5.
The checks are heuristics. They raise friction; they do not claim that every
undeclared read is found. Traced read-sets (KILN04) are the stronger,
future check.

### 10.4 Migration parity

From phase 2 until phase 4, a required CI step computes, for every package,
(a) the legacy input set from the v1-equivalent interim policy and Go tables
and (b) the declaration-derived input set. It fails on any difference that is
not listed in a reviewed, shrinking exceptions file. The only planned
exceptions are the widenings this document names: §6 for Rust, and §13
phase 5 for the sites.

## 11. Language profile v2 and the ports (#20787)

### 11.1 The canonical profile

`code/specs/fixtures/build-tool-v2/language-source-profile.json` holds the
generic part of the v1 registry, with these differences:

- `package_exact_inputs` is removed from the schema;
- the `derivations` of §6 are added;
- `build-inputs.json` is added to `universal_inputs.root_exact_basenames`.

Its schema has no member that can hold a package root. A repository fact
therefore cannot be expressed in it at all.

The v1 `scoped_inputs` (for example "`src/**/*.css` in a TypeScript
package") are already package-relative and generic, and move to v2
unchanged.

### 11.2 How a tool embeds it

- A tool embeds the canonical profile bytes, generated from the canonical
  file. A test asserts **byte equality** between the embedded bytes and the
  canonical file. It does not compare against a digest literal.
- The tool computes the profile identity at runtime (§8.2).
- When the profile changes, all tools regenerate. That should happen a few
  times a year, when a language's rules change. It is the only remaining
  fan-out, and it is the honest kind: the tools' behaviour actually changed.

### 11.3 Conformance cases

v2 conformance cases are **synthetic**. Each case carries its own small
inline tree, its own declarations and its own tracked-file list, and names
the profile by version (`"profile": 2`), never by digest. The runner supplies
the canonical v2 profile to the implementation under test through its
injected profile parameter (CLAUDE.md principle 16: the production lookup
takes the profile as an argument; the binary's composition root passes the
embedded one). Every case therefore exercises the production code path, with
no test-only copy. No case refers to a real repository path.

Required v2 domains: declaration admission (every `BUILD_INPUTS_*` code);
pattern grammar and syntax; `inputs` candidate-set restrictions (pruned,
nested, link); tracked-set restrictions; empty-match; bounds; derivation
rules, including refusals; selection with head and base declarations; the
`test-reads` propagation split; and hash framing vectors.

### 11.4 The ports

- **Phase 1 freezes every port at v1.** Ports keep passing the frozen v1
  cases with their frozen embedded copies. No repository change edits a port
  again.
- A port MAY then adopt v2 at its own pace by implementing the v2 domains.
  `implementations.json` records each port's level (`v1-frozen` or `v2`).
- A port that stays `v1-frozen` is not a failure. That is KILN00 §16's
  freeze, now applied to source selection as well.

## 12. Error codes

Every failure is fail-closed: the package is not hashed, no cache entry is
read or written for it, and its BUILD does not run on the strength of a
partial result. Diagnostics carry the code, the repository-relative path and
the offending pattern, never file contents.

| Code | Meaning |
|---|---|
| `BUILD_INPUTS_BYTES_TOO_LARGE` | Declaration over 65,536 bytes (was `SITE_INPUT_BYTES_TOO_LARGE`) |
| `BUILD_INPUTS_JSON_INVALID` | Not strict JSON per §4.3 (was `SITE_INPUT_JSON_INVALID`) |
| `BUILD_INPUTS_JSON_DEPTH` | Nesting over 64 (was `SITE_INPUT_JSON_DEPTH`) |
| `BUILD_INPUTS_SCHEMA` | Unknown, missing or wrongly typed member; unsorted or duplicate entries; too many entries; unsupported `version`; misplaced `source-profile` |
| `BUILD_INPUTS_NOT_REGULAR` | The declaration, or a matched outside file, is not a regular file |
| `BUILD_INPUTS_PATTERN` | Pattern violates §5.1 or §5.2 |
| `BUILD_INPUTS_EMPTY_MATCH` | A pattern matched nothing |
| `BUILD_INPUTS_TOO_MANY_MATCHES` | Over 100,000 matched files |
| `BUILD_INPUTS_TRACKED_SET_UNAVAILABLE` | The tracked-file set could not be obtained |
| `BUILD_INPUTS_PROFILE_REQUIRED` | An `unknown` package has no `source-profile` |
| `BUILD_INPUTS_DERIVATION` | A §6 derivation could not be completed |
| `BUILD_INPUTS_CONSUMER_MISSING` | A selected `test-reads` consumer is absent from discovery |
| `BUILD_INPUTS_CHANGE_SOURCE_INVALID` | The change source can quote or re-encode paths, or returned an unparseable record (was `SITE_INPUT_CHANGE_SOURCE_INVALID`) |

The superseded draft's sidecar-pairing codes are not carried over. Identity
sidecar pairing is a Forme pipeline invariant, already checked by the site
verifiers. It is not a build-tool input rule: `data/**` admits payloads and
sidecars alike, and the site's own build fails if a pair is broken.

## 13. Rollout

Each phase is its own PR or PR series, and each lists the evidence that
closes it.

| Phase | What lands | Acceptance evidence | Issue |
|---|---|---|---|
| **0** | This specification, plus pointer notes in the superseded and amended specs | Review | all |
| **1: Freeze and detach** | Copy the live v1 registry and boundary into a **Go-only interim** location inside the Go tool. Have the Go tool's production composition root inject the interim policy, while its v1 conformance tests inject the frozen v1 fixture. Point `build_tool_conformance.py sync-boundary` at the interim copy only. Freeze `build-tool-v1/` (§10.2). | A replay of PR #21200's content change (one new blog post) edits files **only** under `code/sites/blog` and the Go tool. `git diff --stat` shows no other build tool. Every port's suite still passes unchanged. | #20787 |
| **2: Reader, inactive** | Go: declaration admission, patterns, tracked-set matching, derivations, selection and hash framing behind a flag. Parity job (§10.4) runs in report mode. v2 profile and synthetic cases land. | Go passes every v2 domain. The parity report is published as a CI artifact. | #20786, #20787 |
| **3: Generate declarations** | A one-time generator turns every interim policy row and every Go repository-input table entry into `build-inputs.json` files, using **exact paths** (no widening yet) and `why` texts taken from the v1 `reason` fields and Go comments. Split by language so each PR is reviewable. Advisory §10.3 checks run. | Parity job required and green, with an empty exceptions list apart from §6's Rust widening. | #20786, #20889 |
| **4: Activate in Go** | The Go tool uses declarations and derivations. The interim policy and `repository_inputs.go`, `products_docs_input.go`, `external_inputs.go`, `board_vm_bluetooth_optional_inputs.go` and `warrant_grammar_reader_inputs.go` are deleted. `build-plan-v2.md` and KILN03 §3.3 are amended. §10.1 becomes required. | The §8.2 profile-change negative control misses on every cache path, including `NeedsBuild` with `affectedSet == nil`. Real site builds of blog, landing page and products pass on the same head. §10.1 is green with an empty allowlist. | #20786, #20787, #20889 |
| **5: Widen the sites** | Blog, landing page and products switch from exact lists to the §4.5 patterns. §10.3 checks become required. | **Content-only acceptance PR:** add one blog post. Its diff touches only `code/sites/blog/data/`. CI selects `unknown/blog` (and the products tests through their `test-reads`), and no macOS leg runs for it. | #20786, #20889 |
| **6: Ports (optional)** | Ports adopt v2 in waves, each deleting its v1 embedded copy and its digest literals. | Each port passes the v2 domains, and `implementations.json` records it. | #20787 |

Phase 1 alone ends the cross-port churn and the macOS cost, because no
repository change touches a port after it. Phases 2–5 then remove the
remaining central policy from the Go tool itself.

## 14. Relation to Kiln

- **KILN00 §6.2.** `inputs` and `reads` carry the same meanings. When a
  package converts to a `kiln 1` BUILD, the M4 translator moves its
  declaration into the BUILD's fields and deletes `build-inputs.json`. A
  package with both is a validator error, so that there is one carrier per
  package. This document proposes adding `test-reads` to KILN00 §6.2 with
  the §7.2 meaning: keyed only for `test`, and not changing what consumers
  build against.
- **KILN03 §3.3.** Item 2 (central boundary inputs) is replaced by "the
  package's declared `reads`, `test-reads` and derived inputs". Item 3
  (ancestor configuration) is unchanged. It is a *cache-key* rule, and is
  deliberately broader than §6, which also drives CI *selection*.
- **KILN07.** Authored change shards and generated BUILD files remain the
  native-execution path. They are not a prerequisite here. A declaration is
  already a per-package shard. Per-file SHA-256 pins, which KILN07 shards
  carry, are deliberately *not* used for input selection, since that would
  bring back a new edit per content change.

## 15. Decisions reversed, and why

| Earlier decision | Where | Reversed because |
|---|---|---|
| Sites list every post by exact name; "not a glob" | `build-tool-conformance.md` §5; `build-tool-site-inputs.md` §3.3 | Fail-closed is preserved by the package hash covering every file under `data/` and by the site verifiers' route checks. The exact list only made every post a shared-policy change. |
| A closed, spec-owned table of exactly two site declarations | `build-tool-site-inputs.md` §3.3 | A closed table is a central registry under another name. It already failed with the products site (#20889). |
| Consumers listed centrally per input (boundary rows) | `repository-source-input-boundary.json` | Central lists conflict and fan out. Consumer-declared reads are sharded by construction. |
| Every port compiles the live registry; tests pin its digest | #20787 decision record | Repository facts in a tool make the tool unusable elsewhere, and turn content PRs into multi-language PRs. Generic profile plus computed identity keeps cache safety without the fan-out. |
| "Reading mutable policy dynamically" is suspect | #20787 | Agreed for *global* policy. A declaration is the package's own hashed input, not global policy (§4.1). |

## 16. Non-claims and open items

- Heuristic undeclared-read checks (§10.3) do not prove completeness. They
  add friction. Traced read-sets (KILN04) are the stronger future check.
- The §6 derivation set is closed at four rules for v2. Other ecosystems
  (Go workspaces, .NET `Directory.Build.props`, `mise.toml`) are declared
  until a reviewed profile change adds a rule.
- Host coverage for the race-safe read protocol keeps the superseded draft's
  §9 matrix and #20886's qualification. This contract does not widen it.
- Phase 3's generator is a one-time migration tool. After phase 4 it is
  deleted rather than kept as a second source of truth.
- Counts in §1 were measured at the head this draft was written on. Each
  phase re-measures its own numbers rather than quoting these.

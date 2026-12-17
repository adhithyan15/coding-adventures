# Build Tool Package Inputs — each package owns its inputs; build tools know languages, not this repository

**Status:** Draft for review. Nothing in this document is active until the
phase that activates it (§13) lands.

**Covers:** #20786 (sites own their authored inputs), #20787 (remove the
registry-fingerprint fan-out), #20889 (the products site). Parent tracker:
#20784.

**Supersedes:** the scope of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md). That draft defined a
closed, two-row table of site declarations. This document replaces the table
with a general package-owned input log. It keeps that draft's strict JSON
admission rules (§4 there) and its race-safe, no-link read protocol (§9
there) by reference, with the `SITE_INPUT_*` codes renamed as listed in §12.

**Amends, on activation:**
[`build-tool-conformance.md`](build-tool-conformance.md) §5 "Language
source-input registry v1" and "Repository source-input boundary v1";
[`build-plan-v2.md`](build-plan-v2.md) (the reserved `site_input_policy`
member generalizes, §9); [`KILN03-legacy-keys.md`](KILN03-legacy-keys.md)
§3.3 item 2 (Kiln legacy keys read declarations instead of the central
boundary file, §14).

**Builds on:** [`KILN07-changelog-package-pilot.md`](KILN07-changelog-package-pilot.md)
(immutable, content-named change shards with per-key chains; a small
key-namespace amendment, §14) and
[`KILN12-change-checkpoint-descriptor.md`](KILN12-change-checkpoint-descriptor.md)
(derived snapshots, §4.7).

**Aligns with:** [`KILN00-kiln-build-system.md`](KILN00-kiln-build-system.md)
§6.2 (the `inputs` / `test-inputs` / `reads` fields) and §16 (the educational
ports are frozen at the legacy level).

**Scope:** the `@inputs:` namespace of each package's change log. §17
describes the end state this is the first slice of: every build fact in
per-package logs, and BUILD files generated at build time rather than
committed.

**Implementation standard:** [`KILN18-hermetic-verified-roadmap.md`](KILN18-hermetic-verified-roadmap.md)
§1. The logic this document calls for lands as VER-compliant Go library
packages, which take capabilities as arguments and are tested against the
simulated host. The Go build tool and Kiln both consume them, so no work is
lost when build-tool retires.

**Runs inside:** [`KILN17-plugin-pipeline.md`](KILN17-plugin-pipeline.md).
The change log described here is one plugin in that model, `changelog-log`,
which taps the `declare` hook. The derivations of §6 are `derive` steps.
Their outputs are hashed, cached and pipelined like any other step
(KILN17 §9).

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
   language implies is declared *by that package*, in that package's own
   change log. There is no global list of consumers.
3. **An append-only log, not a hot file.** A package's inputs are recorded
   as immutable change shards inside that package, like a write-ahead log.
   The present state is computed by replaying and compacting the log. No
   shard is ever edited, so two PRs that both change a package's inputs add
   two new files and do not conflict.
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
| **Package declaration** (repository fact) | the blog reads `data/**`; `rust/game-clock` reads `code/specs/fixtures/game-clock-v1/cases.json` | Append-only change shards in that package's `CHANGELOG.d/`, compacted into a present state (§4) | That package's inputs change (a new shard is appended) |

Nothing else exists. In particular there is no fourth, central home for
repository facts. The v1 registry rows and boundary rows are migrated into
the second and third rows of this table (§13, phase 3), then retired.

## 4. The declaration: an append-only input log

### 4.1 The log

A package's declared inputs are **history, not a file that people edit**.
Each change to them is one immutable **change shard**, appended to the
package's own `CHANGELOG.d/` directory. The package's *present* declaration
is computed by replaying every shard and compacting the result (§4.3). This
is a write-ahead log: the shards are the durable record, and the present
state is derived from them.

This reuses the storage, naming and replay rules of
[`KILN07-changelog-package-pilot.md`](KILN07-changelog-package-pilot.md)
("Authored history, generated present state") instead of inventing a second
scheme:

- A shard is a `kiln-change/1` JSON object with the closed fields `schema`,
  `package`, `note` and `changes`. The file is named
  `kiln-<sha256>.json`, where `<sha256>` is the SHA-256 of its exact bytes.
  `code/packages/go/bitset/CHANGELOG.d/` already holds such a shard beside
  `_meta.md` and `CHANGELOG.md`; a package that has no `CHANGELOG.d/` yet
  creates one in the same layout.
- Each change has exactly `key`, `previous` and `value`. `previous` is the
  sorted list of digests of the canonical preceding changes **for the same
  key** (empty for the first). So every key has its own hash chain.
- A shard is never edited and never deleted. A correction appends a new
  shard. Because the name is the content hash, an edited shard no longer
  matches its name.
- Changes to **different keys commute**. Two PRs that each add a different
  read to the same package add two different files, and git merges them
  without a conflict. Two concurrent changes to the **same** key leave two
  unresolved tips, which replay refuses (§4.5).

This document adds one **key namespace** to `kiln-change/1`, `@inputs:`,
and defines its values. It needs a small KILN07 amendment (§14): that key
grammar admits the namespace, and that each domain adapter ignores keys
outside its own namespace. The generic replay layer is unchanged; KILN07
already keeps it free of language and package knowledge.

| Key | Value when present | Meaning |
|---|---|---|
| `@inputs:source-profile` | `{ "profile": "<lang>", "why": "<text>" }` | §4.6 |
| `@inputs:inputs:<pattern>` | `{ "why": "<text>" }` | an in-package input, package-relative (§5.3) |
| `@inputs:reads:<pattern>` | `{ "why": "<text>" }` | an outside build input, repository-relative |
| `@inputs:test-reads:<pattern>` | `{ "why": "<text>" }` | an outside input that does not propagate to dependents (§7.2) |

A value of `null` removes the key (a **tombstone**, §4.7). A key is parsed
as the literal prefix `@inputs:`, then a kind (`source-profile`, `inputs`,
`reads` or `test-reads`), then, for the three array kinds, one `:` and the
pattern. The pattern is every byte after that colon and may itself contain
`:` (`@inputs:reads:a:b` has pattern `a:b`). It is checked under §5 and
MUST be in canonical spelling (no consecutive `**` segments), so each entry
has exactly one key. Every key that begins with `@` is reserved for
namespaces that a specification defines; an unknown `@` namespace is
`BUILD_INPUTS_SCHEMA`, and no file key can collide with one. Moving an entry
from `reads` to `test-reads` is one shard that sets the old key to `null`
and adds the new one. `why` is 1–512 bytes after decoding: a plain-language
reason, printed when the entry selects the package, because literate
programming applies to build facts too. The shard's `note` says why the
change was made. The `why` values say what each entry is for.

**Replay bounds.** KILN07's limit of 64 digests in one `previous` list is
inherited. In addition to the per-package bounds of §4.4, one run replays at
most **256 MiB** of shard bytes across the whole repository, counting base
and head replays together (`BUILD_INPUTS_LIMIT_EXCEEDED`). Global validation
(§7.4) replays every log on every run, so this bound is what keeps that
cheap and makes a runaway log fail loudly.

**Why a log rather than one `build-inputs.json` per package.** A single
per-package file already removes the cross-repository hot file. But it is
still edited in place, so two PRs that add different reads to one popular
package (a fixture-heavy test harness, the products site) conflict on it.
A log removes that last conflict. It also matches the Kiln design the
build tools were meant to adopt.

### 4.2 Example shard

The blog's first, and probably only, shard
(`code/sites/blog/CHANGELOG.d/kiln-<sha256>.json`):

```json
{
  "changes": [
    { "key": "@inputs:inputs:data/**", "previous": [], "value": { "why": "Forme renders every post, asset and persisted-identity sidecar under data/." } },
    { "key": "@inputs:source-profile", "previous": [], "value": { "profile": "typescript", "why": "The blog is a TypeScript Forme program under code/sites, which discovery classifies as unknown." } }
  ],
  "note": "Declare the blog's authored content as a package-owned subtree (replaces registry row typescript-blog-authored-inputs).",
  "package": "unknown/blog",
  "schema": "kiln-change/1"
}
```

People do not write shards or compute hashes by hand. A recording command
(phase 2, §13), for example `build-tool inputs add --package unknown/blog
--inputs 'data/**' --why '...' --note '...'`, finds the current tip of each
affected key, writes the canonical shard and names it.

### 4.3 Replay and compaction: the present declaration

The tool replays a package's shards under KILN07's rules: canonical JSON,
per-key chains, no timestamp or directory-order dependence, and refusal of
missing predecessors, cycles and multiple unresolved tips. It then
**compacts** the result into the package's **present declaration**, a
canonical object with this shape:

```json
{
  "version": 1,
  "source-profile": "typescript",
  "inputs": [
    { "pattern": "data/**", "why": "Forme renders every post, asset and persisted-identity sidecar under data/." }
  ],
  "reads": [],
  "test-reads": []
}
```

- `version` is the declaration format version, `1`.
- `source-profile` is present only when its key is live.
- Each array holds the live keys of that kind, as `{pattern, why}` entries,
  strictly ascending by the UTF-8 bytes of `pattern`.
- At most **256** live entries in total (`BUILD_INPUTS_SCHEMA`).
- The canonical bytes of this object (sorted keys, compact separators, UTF-8)
  are the **declaration frame**. The frame is what is hashed (§8.1) and
  what saved plans bind (§9). Two histories that compact to the same present
  state have the same frame, so any future compaction scheme that preserves
  the present state never causes a rebuild.

A package with no `@inputs:` keys has the empty present declaration
(`version` 1, three empty arrays), which is valid and means "no declared
inputs".

Compaction is derived and not committed, as KILN07 §"Compaction" and the
[KILN12](KILN12-change-checkpoint-descriptor.md) checkpoint descriptor
define (§4.7). The log itself is never shortened in v1.

The names `inputs` and `reads` follow KILN00 §6.2, so a future `kiln 1`
BUILD can express the same facts one-to-one (§14). KILN00 has
`test-inputs` for in-package test files. This format has no in-package test
split in v1: every in-package input affects the package hash. `test-reads`
is new here, and §14 proposes adding it to KILN00.

### 4.4 Admission and binding

Each shard is admitted under the strict JSON rules of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §4: well-formed UTF-8
with no byte-order mark; exactly one RFC 8259 object; depth limit 64; no
duplicate member names; only the standard escapes; no lone surrogates;
integer tokens without fraction, exponent or sign. In addition:

- one shard is at most **65,536 bytes**; one package has at most **4,096**
  shards and **4 MiB** of shard bytes in total
  (`BUILD_INPUTS_LIMIT_EXCEEDED`);
- the file name MUST equal `kiln-` + the SHA-256 of its exact bytes +
  `.json` (`BUILD_INPUTS_SHARD_NAME`);
- `package` MUST equal the graph key that discovery computed for the
  package whose `CHANGELOG.d/` holds the shard. The graph key and root
  always come from the tool's own traversal, never from shard content. A
  shard copied or moved into another package is
  `BUILD_INPUTS_FOREIGN_SHARD`, which **refuses the package**. It is never
  ignored, because ignoring it would turn a moved package's log into an
  empty declaration;
- only **tracked** shards count. A `kiln-*.json` entry in `CHANGELOG.d/`
  must be in the tracked set with index mode `100644` and without the
  skip-worktree or assume-unchanged bit. Any other `kiln-*` entry
  (untracked, ignored, written by a BUILD, sparse) is
  `BUILD_INPUTS_TRACKED_ABSENT`. A local file therefore cannot change a
  declaration without appearing in the diff;
- a `CHANGELOG.d` that exists but is not a real directory (a symbolic link,
  a file, a junction) is `BUILD_INPUTS_NOT_REGULAR`. It is never read as an
  empty log;
- every file is read with the no-link, race-safe protocol of that
  document's §9. A symbolic link, reparse point, FIFO or directory named
  like a shard is refused rather than followed.

Shards are parsed as data and never evaluated.

The **repository root** is established, and nested repositories and
submodule roots are refused, exactly as in
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §3.4, with
`BUILD_INPUTS_FOREIGN_ROOT` in place of
`SITE_INPUT_DECLARATION_FOREIGN_ROOT`. Every git command in this document
runs from that root.

### 4.5 Concurrent changes to one key

Disjoint keys never conflict. Two PRs that change the **same** key (both
remove the same read, or both rewrite its `why`) each add a shard whose
`previous` names the same old tip. After both merge, the key has two tips,
and replay refuses the package (`BUILD_INPUTS_LOG_CONFLICT`). The fix is an
explicit resolve shard whose `previous` lists both tips, written by the
recording command's `--resolve` mode, as KILN07's `record --resolve` does.

This is **fail-loud, not fail-open**: the package refuses until resolved;
it is never built with one tip silently chosen. To catch the conflict
before it reaches `main`, the replay check runs on the PR's merge result.
GitHub's `pull_request` checkout already is that merge commit. A branch
whose base moved after its checks ran can still meet the conflict on
`main`, where the next run refuses loudly. The conflict is rare (the same
entry changed twice at once), and the repair is one shard.

### 4.6 `source-profile` for `unknown` packages

Discovery classifies a package as `unknown` when it does not sit under
`code/packages/<language>` or `code/programs/<language>`. The repository's
sites (`code/sites/*`) are the current cases. Today the hasher treats an
`unknown` package as TypeScript only if a central `package_exact_inputs`
row names it. That is another repository fact inside the tool.

With this contract:

- A package discovered as `unknown` MAY set the `@inputs:source-profile`
  key, naming a language identifier in the tool's profile. Its ordinary
  inputs are then selected by that profile.
- An `unknown` package without `source-profile` keeps today's behaviour: it
  is refused before traversal (`BUILD_INPUTS_PROFILE_REQUIRED`).
- `source-profile` on a package whose discovery language is *not* `unknown`
  is `BUILD_INPUTS_SCHEMA`. The log cannot re-label a real package.
- Graph keys do not change. `unknown/blog` stays `unknown/blog` (#20786
  explicitly does not require renaming).

### 4.7 Tombstones and compaction

**Tombstones.** Removing an entry appends a change whose `value` is `null`.
The key's chain still exists, and its tip is now the tombstone. Two
consequences:

- **No resurrection.** A branch cut before the removal that later re-adds
  or edits the entry names the *old* tip in `previous`. After merge the key
  has two tips (the tombstone and the stale edit), and replay refuses
  (§4.5). A deleted input never quietly comes back from an old branch.
- Re-adding an entry on purpose is an ordinary change whose `previous` is
  the tombstone.

A tombstoned key is absent from the present declaration. Because shards
are never deleted in v1 (below), every tombstone stays in history, and the
no-resurrection property holds for as long as the log exists.

**Compaction is derived, never committed (v1).** Replaying a package's log
produces its present state. To keep that fast, a tool MAY keep a **local
compaction cache** of the compacted state (including tombstones and per-key
head digests). The cache may stand in **only** for the pure replay and
compaction step. Admission runs on every run regardless: tracked status,
index mode, file type, name equal to content digest, bounds, the `package`
binding (`BUILD_INPUTS_FOREIGN_SHARD`) and `source-profile` legality. The
rules for the cache:

- **Key.** SHA-256 over a domain tag
  (`coding-adventures/build-inputs/compaction/v1`), the replay and admission
  semantics version, the profile identity (§8.2), the package's graph key
  and canonical root, and the sorted list of `(shard file name, shard bytes
  digest)` for every shard in the log. A tool upgrade, a profile change, a
  package move or any added, changed or missing shard therefore misses.
- **Location.** Process memory, or a directory outside the repository and
  outside any path that a BUILD can write. Never inside the checkout.
- **Authoritative runs** (CI, and any run that writes persistent cache
  entries or saved plans) MUST NOT use compaction-cache entries written by
  an earlier process. They replay in full, which the bounds of §4.1 keep
  cheap. The cache is a developer-machine convenience.
- It has no authority: a miss, a corrupt entry or a missing cache means a
  full replay, never an empty declaration.

This is the "SSTable, not a journal" derived snapshot of KILN07
§"Compaction".

**No shard is deleted in v1.** A deleted or modified shard is
`BUILD_INPUTS_SHARD_DELETED`, enforced by the build tool itself (§7.1) as
well as by the PR check (§10.2b). Committed checkpoints that would let old
shards be retired (so a log's length stops growing) need a trusted-retention
specification. §16 lists the properties that specification must meet. v1
logs are a few shards per package, and the replay bounds of §4.1 make a log
that grows too long fail loudly rather than slowly.

**Package removal and moves.** Removing a package deletes its log with it.
That is the one sanctioned way shards disappear, and it is defined against
the **tracked trees**, never against what the current host's discovery
sees. Deleting any shard under root `R` is allowed only if all three hold:

1. the base tree has a BUILD front of **any** platform variant at `R`
   (`BUILD`, `BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux`,
   `BUILD_windows`, and later a log-carried recipe);
2. the head tracked set has **no** front of any variant at `R`; and
3. **every** tracked `kiln-*.json` under `R/CHANGELOG.d/` at base is deleted
   at head.

Any other shard deletion, including deleting the fronts but leaving some
shards, or deleting only the Linux-visible `BUILD` while `BUILD_windows`
remains, is `BUILD_INPUTS_SHARD_DELETED`. (Host discovery alone would be
unsafe here: on Linux a package whose only remaining front is
`BUILD_windows` looks absent, so a host-based rule would let one PR roll a
Windows-built package's log back without anyone seeing it.) The change check lists every `test-reads` consumer
and every declaration that disappears, so a guard package cannot vanish
unnoticed. Moving a package is a removal plus a new package whose log
starts with a fresh genesis shard. The review shows the old and new present
declarations side by side.

### 4.8 Worked examples (present declarations)

Each example below is the package's **present declaration**, the compacted
result of its log. The shards that produce it look like §4.2.

**Blog** (`code/sites/blog`), replacing the 63-path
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

**Landing page** (`code/sites/landing-page`):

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
(`code/packages/rust/game-clock`), replacing boundary row
`repository-rust-game-clock-inputs`:

```json
{
  "version": 1,
  "reads": [
    { "pattern": "code/packages/rust/Cargo.lock", "why": "The proof build pins exact dependency versions through the workspace lock." },
    { "pattern": "code/specs/fixtures/game-clock-v1/cases.json", "why": "Conformance tests include the GAME10 v1 cases." },
    { "pattern": "code/specs/game-clock.warrant", "why": "Tests include the exact Warrant model." }
  ]
}
```

(`.cargo/config.toml` and the workspace `Cargo.toml` are derived, §6. The
workspace `Cargo.lock` is not derived, for the reason given in §6.)

**A Python uv workspace member**
(`code/packages/python/clock`), replacing that package's
membership in boundary row `python-uv-workspace-manifest`:

```json
{
  "version": 1,
  "reads": [
    { "pattern": "code/packages/python/pyproject.toml", "why": "This package's BUILD runs project-aware uv, which reads the workspace manifest." }
  ]
}
```

When a package moves off `uv`, the same PR appends one shard that
tombstones this read. Only that package changes, and no build tool does. Compare PR #20769, which had to edit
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

Matching MUST run in O(|pattern| × |path|) time with no backtracking
blow-up. Consecutive `**` segments are collapsed before matching, and a
pattern MAY contain at most 16 wildcard characters (`*`, `?` and class
openers counted together; `BUILD_INPUTS_PATTERN` beyond that). Each declared
array is compiled and validated in full before any candidate is matched, as
the conformance spec already requires for declared globs.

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

**`inputs`** (package-relative). An `inputs` pattern MUST have one of two
forms, otherwise `BUILD_INPUTS_PATTERN`:

- an **exact file** path with no wildcard (`landing.css`); or
- a **subtree** `<dir>/**`, where `<dir>` is one or more literal segments
  with no wildcard (`data/**`). `**/*.md`, `data/*.md` and `data/**/*.md`
  are not allowed.

The directory `<dir>` is the pattern's **admitted subtree**, and **every**
file in it is an input. There is deliberately no way to admit a directory
but hash only some of its files: whatever the build could read there and
the hash skipped would be a stale-cache hole.

An admitted subtree is admitted **whole or not at all**. Skipping is not
allowed inside it, because anything the build can read but the hash skips
is a stale-cache hole. Inside every admitted subtree, under the rules of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §7 applied to that
subtree as an authored tree:

- **Entry types (§7.1 there).** Every entry is a directory or a regular
  file, on the repository root's mount, with link count one. A symbolic
  link, reparse point, FIFO, socket, device, mount crossing or multiply
  linked file is `BUILD_INPUTS_NOT_REGULAR`. It is refused, not skipped.
  The subtree root itself must be a real directory.
- **Names (§7.2 there).** Portable-name rules apply, including the
  persisted-identity sidecar form `.<name>.id.json` that §7.2 there admits.
  A name in `generated_directory_components` (a `dist/`, `node_modules/` or
  `build/` under `data/`) and a case-colliding pair (`Post.md` beside
  `post.md`) are `BUILD_INPUTS_ENTRY_REFUSED`.
- **No nested package.** A BUILD front anywhere inside an admitted subtree
  is `BUILD_INPUTS_ENTRY_REFUSED`. Otherwise adding `data/sub/BUILD` would
  silently move `data/sub/**` out of the site's hash while the site still
  reads it.
- **Bounds and snapshots (§7.3 and §7.4 there)** apply per subtree, and in
  aggregate per package.

Outside admitted subtrees, the ordinary package walk is unchanged.

The ordinary walk MUST NOT descend into an admitted subtree a second time:
the subtree is captured once (§8.1).

**`reads` and `test-reads`** (repository-relative). The pattern is matched
against the **tracked-file set** of the invocation's checkout: the paths
that `git ls-files -z` lists from the repository root, as raw bytes. Then:

- The tracked set is read with each entry's index mode and flags (for
  example `git ls-files -z --stage -t -v`). A matched entry whose index mode
  is not `100644` or `100755` (a symbolic link `120000`, a gitlink
  `160000`) is `BUILD_INPUTS_NOT_REGULAR`. It is never followed.
- A matched entry that has the **skip-worktree** bit (sparse checkout), the
  **assume-unchanged** bit, or no working-tree file is
  `BUILD_INPUTS_TRACKED_ABSENT`. CI's lean sparse checkout
  (`LEAN_SPARSE_PATTERNS` in `ci.yml`) excludes paths that some packages
  read. A selected package with such a read is refused, never hashed
  without the file; the checkout must then include it. Object-store mode
  (§8.3) refuses such entries too, because skip-worktree hides local edits
  from `git status`.
- A matched path whose working-tree entry is not a regular file is
  `BUILD_INPUTS_NOT_REGULAR`.
- Untracked and ignored files are never matched, so a local `.env`, a
  credentials file or build output cannot become an input by accident. But
  an untracked or ignored file that a **wildcard** pattern would match, if
  it were tracked, is a hazard: a build that globs the same directory reads
  it while the hash does not. Such a file is
  `BUILD_INPUTS_TRACKED_ABSENT`, detected without opening it, by listing
  `git ls-files -z -o` and `git ls-files -z -o -i --exclude-standard`
  limited to the pattern's literal prefix.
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

A pattern that matches **zero** admitted files is
`BUILD_INPUTS_EMPTY_MATCH`. Only present, admitted matches count: a skipped
or absent entry never satisfies this rule. That
catches typos, renames and deleted fixtures at the moment they happen,
instead of leaving a declaration that silently selects nothing. (During
change *selection*, §7.1 still treats a deletion of a declared file as a
change, because it matches against the base revision too.)

### 5.5 Bounds

- At most **100,000** distinct files matched by one package's three arrays
  combined (`BUILD_INPUTS_TOO_MANY_MATCHES`). The broadest current consumer,
  the Mosaic repository walk, matches well under this. The bound exists to
  make a runaway pattern fail loudly, not to ration CI.
- Each file outside an admitted subtree (`reads`, `test-reads`, derived
  inputs) is at most **8 MiB**, and their total per package is at most
  **256 MiB**. Admitted subtrees keep the §7.3 bounds of the site draft. A
  reader requests one byte beyond each bound, so the crossing is observed.
  Exceeding a bound is `BUILD_INPUTS_LIMIT_EXCEEDED`. Phase 2's parity
  report (§10.4) measures real packages against these bounds before they
  are enforced.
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
| typescript | For every `tsconfig*.json` directly in the package root, follow `extends` transitively. Each file reached is an input. Details below. | `typescript-workspace-configuration` (306 roots), `typescript-program-workspace-configuration` |
| starlark (any BUILD front evaluated as Starlark) | Each `load()` target the evaluator resolves is an input. | the five `starlark-*-library-rule-consumers` rows (80 roots) |
| rust | Walking up from the package root to the repository root: each tracked ancestor `.cargo/config.toml` and `.cargo/config`; each ancestor `rust-toolchain` and `rust-toolchain.toml`; and each ancestor `Cargo.toml` up to and including the nearest one with a `[workspace]` table, or every ancestor `Cargo.toml` up to the repository root if none has one. This is Cargo's and rustup's own discovery. | `rust-cargo-target-configuration`, `rust-root-workspace-manifest` |
| haskell | If the package root has no `cabal.project`, the nearest tracked ancestor `cabal.project` is an input, together with any `cabal.project.freeze` and `cabal.project.local` beside it. This is Cabal's own project discovery. | `haskell-workspace-project` |

**TypeScript `extends` details.** `extends` may be a string or, as
TypeScript 5.0 allows, an array. Each element must be a string, otherwise
`BUILD_INPUTS_DERIVATION`. A relative value (starting `./` or `../`) is
resolved lexically against the referencing file's directory and normalized,
and the result must be in the tracked set, **before** anything is opened.
An escaping or untracked target is refused without being opened. A bare
specifier (`@tsconfig/node20`) is resolved from `package-lock.json` alone,
never by reading `node_modules`, so derivation works on runs that never
installed dependencies. It is accepted only if the lock (already an input)
resolves that package from a registry URL with an `integrity` value; the
pinned lock entry is then the input, opaquely, and nothing under
`node_modules` is read. A bare specifier that resolves to a `file:`, `link:` or workspace
package (which would point back into tracked repository files) is
`BUILD_INPUTS_DERIVATION` unless a declared `reads` entry covers the target.

**Other `tsconfig` fields that read outside the package.** `tsc` also
reads files named by `compilerOptions.paths`, `include`, `files`,
`references` and `typeRoots`. Each such value that resolves outside the
package root MUST be covered by a declared `reads` entry or by a dependency
edge to the package that contains it. Otherwise the package is refused with
`BUILD_INPUTS_DERIVATION`. (Existing cases, such as `paths` mappings into a
dependency's `src`, are dependency edges already; phase 3's generator
reports the rest.) `rootDir` and `rootDirs` only describe output layout and
cause no reads, so they are not checked.

**Why the Rust lockfile is not derived.** Cargo reads the workspace
`Cargo.lock` unconditionally, but a crate's build depends only on its own
slice of it. The root `code/packages/rust/Cargo.lock` changed 190 times in
the 30 days before this draft, and about 1,600 `Cargo.toml` manifests sit
below it.
Deriving the whole file would rebuild every crate on every one of those
changes. It therefore stays a **declared** `reads` for the crates that need
exact-lock behaviour (today's three v1 rows). This is a known gap, listed in
§16. A per-crate lock projection is the right future derivation.

**Derivations at base and head.** §7.1 evaluates derivations against the
base revision as well as head, so deleting or moving an ancestor
configuration file selects its former consumers.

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
changes. That is a small extra cost, and it is the correct answer to "what
does Cargo read".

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
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §11.1 apply,
with one adaptation: where that section says a failed, unavailable or
unparseable change source selects "every active site", here it selects
**every discovered package, on every platform**, or refuses the run with
`BUILD_INPUTS_CHANGE_SOURCE_INVALID`. It never selects nothing. A legacy
hash-based fallback is allowed only if it uses the full §8.1 hash), a
changed path `p` selects package `X` when **any** of the following holds:

1. `p` is under `X`'s root and is selected by `X`'s language profile today
   (unchanged behaviour);
2. `p` matches one of `X`'s `inputs` patterns (package-relative);
3. `p` matches one of `X`'s `reads` or `test-reads` patterns, or is one of
   `X`'s derived inputs;
4. `p` is a shard in `X`'s `CHANGELOG.d/` (`kiln-*.json`),
   whether added, modified or deleted. These are universal inputs (§11.1),
   so this is covered by 1, but stated for clarity.

Conditions 2 and 3 are evaluated against **both** the head and the base
revision of `X`: its declaration *and* its §6 derivations. A file that a PR
deletes no longer exists at head, but the base declaration still names it,
so the deletion selects its old consumer. Likewise, deleting an ancestor
`.cargo/config.toml`, or adding a nearer `[workspace]` that hides the old
root `Cargo.toml`, selects every crate whose base derivation included the
old file. A declaration that a PR deletes selects its package by
condition 4.

As a conservative backstop that does not depend on base evaluation, a
changed path whose basename is a derivation trigger (`tsconfig*.json`,
`*.star`, `Cargo.toml`, `.cargo/config`, `.cargo/config.toml`,
`rust-toolchain`, `rust-toolchain.toml`, `cabal.project`,
`cabal.project.freeze`, `cabal.project.local`), **wherever it lies**,
selects every package of that rule's profile below the path's directory.
In addition, whenever the change set touches any derivation trigger, the
base derivations of **every** package of that rule's profile are computed
(or all of them are selected). The base-equals-head shortcut below never
applies to derivations once a trigger changed, because a file that only the
base set contained cannot be found from the head set.

Pattern matching for selection is purely textual on the changed path. It
does not consult the tracked set or the filesystem, so a change that
introduces an inadmissible file still selects the package, and the
subsequent hash then fails closed (as in the superseded draft's §11.1).

**Reading the base declaration.** For each package that has a shard path
in the change set, the tool replays its log as it was at base. It lists the
base shards with `git ls-tree -z <base> -- <root>/CHANGELOG.d/` and reads
each with `git cat-file blob --end-of-options <base>:<path>` (never
`git show`, which can apply textconv filters), after checking that the base
entry's mode is `100644` or `100755`. The same admission and replay rules
apply. Base derivation inputs are read the same way. For packages whose
shards and derivation triggers did not change, base equals head and no read
is needed. If a base read fails for any reason other
than "the path does not exist at base", that package is selected. It is
never dropped. If the change set **deletes or modifies** a shard of that
package, a failed base read refuses the run instead, because the deletion
check (`BUILD_INPUTS_SHARD_DELETED`) could not be performed.

**The tool enforces log integrity itself.** On every diff-mode run, for
every package whose `CHANGELOG.d/` appears in the change set, the tool
checks that no existing shard was modified or deleted, other than by a
package removal that meets all three conditions of §4.7, evaluated on the
tracked base and head trees with every BUILD front variant counted. This does not depend on the PR check of §10.2b.

### 7.2 What a selection propagates to

| Matched through | The package is | Its dependents are |
|---|---|---|
| ordinary profile input, `inputs`, `reads`, derived input, a log shard | changed | selected through the normal graph closure |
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

### 7.4 Global validation

Selection only looks at packages that a changed path matches. A package
whose head log or head derivation cannot be evaluated has no patterns to
match, so it would quietly stop being selected: a guard that is no longer
scheduled looks exactly like a guard that passes. Therefore, on **every**
run, before change filtering, shard filtering or plan replay, the tool:

1. replays the head log of every discovered package (§4.3); and
2. computes the head derivations of every package (§6).

Any failure (malformed shard, `BUILD_INPUTS_LOG_CONFLICT`,
`BUILD_INPUTS_FOREIGN_SHARD`, a failed derivation such as an `extends`
target that a PR renamed away) **selects and refuses** that package, which
fails the run. It is never treated as an empty declaration. This is the
site draft's §3.5 global check, applied to every package. "Every package"
means **all-platform discovery** (every BUILD front variant, as the Go
tool's `DiscoverPackagesAllPlatforms` does), so that a package whose only
front is `BUILD_windows` is still validated on a Linux run. The deletion
check of §7.1 uses the same all-platform view. Admission runs in full every
time; the replay bound (§4.1) keeps the replay itself cheap.

So the two TypeScript programs that extend
`code/packages/typescript/tsconfig.base.json` from outside its directory
are protected twice: a PR that deletes or renames that file is caught by
base derivation (§7.1), and the head derivation failure refuses the run.

## 8. Hashing and cache identity

### 8.1 The package hash

A package's source hash covers, in one domain-separated, length-framed
sequence:

1. the files its language profile selects (unchanged);
2. its `inputs` matches, as package-relative paths;
3. its `reads` and derived inputs, as repository-relative paths, framed with
   a distinct tag so that a package-relative `a/b` and a repository-relative
   `a/b` can never collide;
4. its **declaration frame** (§4.3), the canonical bytes of the compacted
   present declaration, under its own tag. The shard files are also
   universal inputs (item 1), so editing the log selects the package, but
   the frame is what makes the hash depend on the declaration's *meaning*.

Each file contributes `(tag, path bytes, SHA-256 of contents)`, sorted by
`(tag, path bytes)`. Paths are framed, so a same-content rename changes the
hash.

`test-reads` matches are framed into **every** cache key of the declaring
package (build and test alike), and are excluded only from the hash that
*dependents* see. A tool with separate build and test keys therefore cannot
reuse stale build output after a `test-reads` file changed. This is the
cache counterpart of §7.2.

**One capture.** Every byte that enters a package's hash comes from a single
capture under the race-safe protocol of
[`build-tool-site-inputs.md`](build-tool-site-inputs.md) §9, revalidated
under its §7.4:

- in-package files, admitted subtrees and the log shards from pinned
  traversal of the package root;
- `reads`, `test-reads` and derived inputs from pinned, no-link component
  traversal **from the repository-root handle**, never by name;
- each shard's bytes that were parsed and replayed are the very buffer that
  is hashed.

The legacy `Lstat`-then-open-by-name reader is not used for any byte of a
package that has a declaration or a derived input. **After the build**, and
before any cache entry is written, the tool re-captures and re-hashes the
package's inputs. If the result differs from the pre-build hash, nothing is
written to the cache and the package fails with
`BUILD_INPUTS_CHANGED_DURING_READ`. A BUILD that rewrites its own (or a
parallel package's) inputs therefore cannot store a pass under a key for
bytes it did not build from. (This detects net change only: a BUILD that
rewrites an input and restores it before finishing is not detected. BUILD
code is cooperative in this model, as in the site draft.)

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

### 8.3 Hosts without the race-safe protocol

The §9 protocol of the site draft is qualified on Linux/amd64 only. Its
§9.3 refuses every other host before any I/O, and forbids adding a
check-then-open fallback "merely to claim parity". CI runs the Go tool on
macOS and Windows legs too. On those hosts a declaration-aware tool MUST use
**object-store mode**, and nothing else:

- The log shards, the package's **ordinary** in-package files, admitted
  subtrees, `reads`, `test-reads` and derived inputs are all read from the
  git object store at `HEAD`
  (`git cat-file blob --end-of-options HEAD:<path>`, mode-checked as in
  §7.1). Content-addressed blobs cannot be swapped by a racing writer, and
  a symbolic link is a `120000` entry, which is refused.
- Before hashing, the tool verifies that the working tree is clean for every
  such path: `git -c core.fsmonitor=false -c core.untrackedCache=false
  status --porcelain=v1 -z --untracked-files=all --ignored=matching`, with
  pathspecs covering every hashed file, every admitted-subtree directory and
  every wildcard pattern, is empty; and no matched entry has the
  skip-worktree or assume-unchanged bit. If not, the package is refused with
  `BUILD_INPUTS_TRACKED_ABSENT`.
- "Clean" in git's sense does not mean the working-tree bytes equal the
  blob. A hashed path is refused with `BUILD_INPUTS_TRACKED_ABSENT` when its
  checkout is **not byte-identical** to its blob: it has a `filter`,
  `ident` or `working-tree-encoding` attribute (per
  `git check-attr -z --stdin`), or its effective line ending on checkout is
  CRLF (attribute `eol=crlf`, or `text`/`text=auto` with `core.eol=crlf` or
  `core.autocrlf=true`, which is the default on GitHub's Windows runners).
  `text`, `text=auto` and `eol=lf` with `core.autocrlf` `false` or `input`
  are byte-identical for committed LF content and are allowed. That matters
  here: the root `.gitattributes` sets `* text=auto eol=lf` for every file,
  so refusing on `text` alone would refuse every package. The Windows leg
  must check out with `core.autocrlf=false` before declarations activate
  there.
- As an independent detection layer, the tool SHOULD compare each hashed
  working-tree file with its blob (`git hash-object --no-filters` against
  the index entry) and refuse on any difference.
- The clean check is repeated after the build. A difference is
  `BUILD_INPUTS_CHANGED_DURING_READ`.
- The tool neither reads nor writes **persistent** cache entries for such a
  package, or for any of its dependents, in this mode. It rebuilds. This
  costs CI time on those legs and is the price of not having a qualified
  race-safe reader there.

When #20886 qualifies a host, that host moves from object-store mode to the
§8.1 capture. No other fallback exists on any host.

## 9. Saved plans

A saved plan records decisions made under certain declarations. The reserved
schema-2 member of [`build-plan-v2.md`](build-plan-v2.md),
`site_input_policy`, is generalized on activation to `package_input_policy`:

- the profile identity (§8.2); and
- a sorted map from graph key to the SHA-256 of that package's declaration
  frame (§4.3).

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

### 10.2b Log shards are immutable

A required check fails if the change set **modifies** any existing
`CHANGELOG.d/kiln-*.json`, or **deletes** one other than by a package
removal that meets all three conditions of §4.7. The build tool enforces the same rule itself (§7.1);
this check exists to fail early with a clear message. The content-addressed name already catches an edit at
replay; this check catches it at the PR, with a clear message. Negative
controls: a one-byte edit to a shard; deletion of a tip shard; replacing
`CHANGELOG.d` with a symbolic link; deleting `BUILD` and one shard while
`BUILD_windows` remains; deleting every front but only some shards. Deleting a tip without this check would silently roll the key
back to its previous value, which is exactly the fail-open a log must not
allow.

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

**Narrowing is flagged, by coverage.** Any change that makes a package
selected by **fewer** paths can hide a guard. For example, PR 1 drops a
read (selecting the guard once, harmlessly), and PR 2 then edits the
fixture without selecting the guard at all. Two concurrent PRs can also
narrow across different keys without conflicting (one drops `reads:a.json`
because `*.json` covers it, the other drops `*.json` because `a.json` is
listed). So the PR check computes narrowing on the **merge result** by
coverage, not by key: for each package, the tracked paths that would
select it under the base declaration and derivations but not under the head
ones, plus any change to `source-profile`. Every such package and path is
listed in the check summary for reviewer attention, whatever caused it
(tombstone, re-classification to `test-reads`, a dropped `inputs` subtree,
a package removal). The daily full build on `main` (`cross_os_full`)
rebuilds everything, which bounds how long a wrongly narrowed declaration
can hide a failure.

### 10.4 Migration parity

From phase 2 until phase 4, a required CI step computes, for every package,
(a) the legacy input set from the v1-equivalent interim policy and Go tables
and (b) the declaration-derived input set. It fails on any difference that is
not listed in a reviewed, shrinking exceptions file. An exception may only
**widen** the declaration-derived set relative to the legacy set, never
narrow it. The only planned exceptions are the widenings this document
names: §6 for Rust, and §13 phase 5 for the sites.

## 11. Language profile v2 and the ports (#20787)

### 11.1 The canonical profile

`code/specs/fixtures/build-tool-v2/language-source-profile.json` holds the
generic part of the v1 registry, with these differences:

- `package_exact_inputs` is removed from the schema;
- the `derivations` of §6 are added;
- a new universal rule makes every `kiln-*.json` file directly in a
  package's `CHANGELOG.d/` an input of that package, in every language and
  both collection modes.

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

Required v2 domains: log admission, replay, tombstones, conflicts, the
compaction-cache key, global validation and the deletion rule (every
`BUILD_INPUTS_*` code);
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
| `BUILD_INPUTS_BYTES_TOO_LARGE` | A shard over 65,536 bytes (was `SITE_INPUT_BYTES_TOO_LARGE`) |
| `BUILD_INPUTS_JSON_INVALID` | Not strict JSON per §4.4 (was `SITE_INPUT_JSON_INVALID`) |
| `BUILD_INPUTS_JSON_DEPTH` | Nesting over 64 (was `SITE_INPUT_JSON_DEPTH`) |
| `BUILD_INPUTS_SCHEMA` | Unknown, missing or wrongly typed member; unsorted or duplicate entries; too many entries; unsupported `version`; misplaced `source-profile` |
| `BUILD_INPUTS_NOT_REGULAR` | A shard, an entry in an admitted subtree, or a matched outside file is not a regular file (link, special file, mount crossing, multiple links, non-`1006xx` index mode) |
| `BUILD_INPUTS_ENTRY_REFUSED` | Generated-directory name, non-portable name, case collision or nested BUILD front inside an admitted subtree |
| `BUILD_INPUTS_SHARD_NAME` | A shard's file name is not `kiln-` + the SHA-256 of its bytes |
| `BUILD_INPUTS_FOREIGN_SHARD` | A shard's `package` is not the package whose log holds it; the package is refused |
| `BUILD_INPUTS_FOREIGN_ROOT` | Nested repository or submodule root (was `SITE_INPUT_DECLARATION_FOREIGN_ROOT`) |
| `BUILD_INPUTS_LOG_CONFLICT` | Replay found a missing predecessor, a cycle or more than one unresolved tip for a key |
| `BUILD_INPUTS_SHARD_DELETED` | A shard was modified, or deleted other than by a §4.7 package removal (all fronts of every variant gone and every shard deleted); or a base read needed for this check failed |
| `BUILD_INPUTS_PATTERN` | Pattern violates §5.1 or §5.2 |
| `BUILD_INPUTS_EMPTY_MATCH` | A pattern matched nothing |
| `BUILD_INPUTS_TOO_MANY_MATCHES` | Over 100,000 matched files |
| `BUILD_INPUTS_LIMIT_EXCEEDED` | A per-file, aggregate-byte, shard-count or shard-byte bound was crossed |
| `BUILD_INPUTS_TRACKED_ABSENT` | A matched tracked file or shard is absent, sparse (skip-worktree), assume-unchanged or untracked; an untracked or ignored file matches a wildcard read; or object-store mode found a dirty or byte-transforming path |
| `BUILD_INPUTS_CHANGED_DURING_READ` | Re-capture after the build differs from the pre-build capture; nothing is cached |
| `BUILD_INPUTS_TRACKED_SET_UNAVAILABLE` | The tracked-file set could not be obtained |
| `BUILD_INPUTS_PROFILE_REQUIRED` | An `unknown` package has no `source-profile` |
| `BUILD_INPUTS_DERIVATION` | A §6 derivation could not be completed |
| `BUILD_INPUTS_CONSUMER_MISSING` | A selected `test-reads` consumer is absent from discovery |
| `BUILD_INPUTS_CHANGE_SOURCE_INVALID` | The change source can quote or re-encode paths, or returned an unparseable record (was `SITE_INPUT_CHANGE_SOURCE_INVALID`) |

There is **no check-then-open fallback on any host**. A host without the
qualified race-safe reader uses object-store mode (§8.3) or refuses.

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
| **1: Freeze and detach** | Copy the live v1 registry and boundary into a **Go-only interim** location inside the Go tool. Have the Go tool's production composition root inject the interim policy, while its v1 conformance tests inject the frozen v1 fixture. Point `build_tool_conformance.py sync-boundary` at the interim copy only. Freeze `build-tool-v1/` (§10.2). The Go tool computes the interim policy's identity **at runtime** and binds it everywhere the v1 digest constant is bound today (hasher, `validator` `RegistrySHA256`, the `graphdiff` boundary), so an interim-policy edit cannot reuse a stale pass during phases 1–3. | A replay of PR #21200's content change (one new blog post) edits files **only** under `code/sites/blog` and the Go tool. `git diff --stat` shows no other build tool. Every port's suite still passes unchanged. The §8.2 negative control (change only the interim policy, run with no diff base, observe a miss on every cache path including `NeedsBuild` with `affectedSet == nil`) passes. | #20787 |
| **2: Reader, inactive** | Go: log admission and replay, tombstones, the local compaction cache, global validation, the recording command (`build-tool inputs add/remove/resolve`), patterns, tracked-set matching, derivations, selection and hash framing behind a flag. The KILN07 key-namespace amendment lands. Parity job (§10.4) runs in report mode. v2 profile and synthetic cases land. | Go passes every v2 domain. The parity report is published as a CI artifact. | #20786, #20787 |
| **3: Generate declarations** | A one-time generator turns every interim policy row and every Go repository-input table entry into one genesis log shard per consuming package, using **exact paths** (no widening yet) and `why` texts taken from the v1 `reason` fields and Go comments. Split by language so each PR is reviewable. Advisory §10.3 checks run. | Parity job required and green, with an empty exceptions list apart from §6's Rust widening. | #20786, #20889 |
| **4: Activate in Go** | The Go tool uses declarations and derivations: the §8.1 capture on qualified hosts and object-store mode (§8.3) on the others. The interim policy and `repository_inputs.go`, `products_docs_input.go`, `external_inputs.go`, `board_vm_bluetooth_optional_inputs.go` and `warrant_grammar_reader_inputs.go` are deleted. `build-plan-v2.md` and KILN03 §3.3 are amended. §10.1 becomes required. | The §8.2 profile-change negative control misses on every cache path, including `NeedsBuild` with `affectedSet == nil`. Real site builds of blog, landing page and products pass on the same head, on Linux, macOS and Windows legs. §10.1 is green with an empty allowlist. | #20786, #20787, #20889 |
| **5: Widen the sites** | Blog, landing page and products switch from exact lists to the §4.8 patterns. §10.3 checks become required. | **Content-only acceptance PR:** add one blog post. Its diff touches only `code/sites/blog/data/` (no shard is needed, because `data/**` already covers it). CI selects `unknown/blog` (and the products tests through their `test-reads`), and no macOS leg runs for it. | #20786, #20889 |
| **6: Ports (optional)** | Ports adopt v2 in waves, each deleting its v1 embedded copy and its digest literals. | Each port passes the v2 domains, and `implementations.json` records it. | #20787 |

Phase 1 alone ends the cross-port churn and the macOS cost, because no
repository change touches a port after it. Phases 2–5 then remove the
remaining central policy from the Go tool itself.

## 14. Relation to Kiln

- **KILN07.** This document uses KILN07's shard format, naming, per-key
  chains and replay. It needs one amendment there: `kiln-change/1` keys
  admit the `@inputs:` namespace of §4.1, and each domain adapter (the
  bitset recipe adapter today, the input adapter here) ignores keys outside
  its own namespace. KILN07's per-file SHA-256 keys stay specific to its
  execution pilot. They are deliberately *not* used for input selection,
  since a shard per content edit would bring back an edit per blog post.
- **KILN12.** The local compaction cache of §4.7 is a derived snapshot in
  KILN12's sense: it never bypasses history validation, because its key
  covers every shard. Committed checkpoints that would retire shards are
  out of scope (§16), consistent with KILN07 and KILN12.
- **KILN00 §6.2.** `inputs` and `reads` carry the same meanings, so the
  `@inputs:` log can later be rendered into a generated `kiln 1` BUILD
  (§17). This document proposes adding `test-reads` to KILN00 §6.2 with the
  §7.2 meaning: keyed only for `test`, and not changing what consumers build
  against.
- **KILN03 §3.3.** Item 2 (central boundary inputs) is replaced by "the
  package's declared `reads`, `test-reads` and derived inputs". Item 3
  (ancestor configuration) is unchanged. It is a *cache-key* rule, and is
  deliberately broader than §6, which also drives CI *selection*.

## 15. Decisions reversed, and why

| Earlier decision | Where | Reversed because |
|---|---|---|
| Sites list every post by exact name; "not a glob" | `build-tool-conformance.md` §5; `build-tool-site-inputs.md` §3.3 | Fail-closed is preserved because the admitted subtree is hashed whole, and anything in it that could escape or hide from the hash (links, special files, generated-directory names, nested BUILD fronts, case collisions) is refused rather than skipped (§5.3). The site verifiers' route checks remain. The exact list only made every post a shared-policy change. |
| A closed, spec-owned table of exactly two site declarations | `build-tool-site-inputs.md` §3.3 | A closed table is a central registry under another name. It already failed with the products site (#20889). |
| Consumers listed centrally per input (boundary rows) | `repository-source-input-boundary.json` | Central lists conflict and fan out. Consumer-declared reads are sharded by construction. |
| Every port compiles the live registry; tests pin its digest | #20787 decision record | Repository facts in a tool make the tool unusable elsewhere, and turn content PRs into multi-language PRs. Generic profile plus computed identity keeps cache safety without the fan-out. |
| "Reading mutable policy dynamically" is suspect | #20787 | Agreed for *global* policy. A declaration is the package's own hashed, append-only history, not global policy (§4.1, §8.1). |

## 16. Non-claims and open items

- Heuristic undeclared-read checks (§10.3) do not prove completeness. They
  add friction. Traced read-sets (KILN04) are the stronger future check.
- The §6 derivation set is closed at four rules for v2. Other ecosystems
  (Go workspaces, .NET `Directory.Build.props`, `mise.toml`) are declared
  until a reviewed profile change adds a rule.
- Host coverage for the race-safe read protocol keeps the superseded draft's
  §9 matrix and #20886's qualification. This contract does not widen it.
- **The Rust workspace lockfile is not derived** (§6). A crate that relies on
  exact lock behaviour must declare it. A per-crate lock projection is the
  right future derivation.
- **Committed checkpoints and shard retirement** need a separate
  trusted-retention specification before any shard may be deleted. Review
  of this draft set the properties it must have:
  (a) the build tool itself verifies every checkpoint on every diff-mode
  run, not only a PR check;
  (b) a failed base read while shards are deleted or a checkpoint is added
  refuses, never merely selects;
  (c) a checkpoint is valid only if byte-identical to the tool's own
  canonical output for "previous checkpoint + deleted shards" at base,
  covering the exact covered set, every key including tombstones, and exact
  head digests;
  (d) every `previous` of a remaining change names a checkpoint head or a
  remaining change for the same key, and a new genesis for a key the
  checkpoint holds is a conflict;
  (e) a non-directory `CHANGELOG.d` is never an empty log.
  Until then the local compaction cache (§4.7) provides the speed, and the
  log only grows.
- **Same-key conflicts can reach `main`** when a branch's checks ran before
  its base moved (§4.5). They fail loudly and are repaired by one resolve
  shard. A merge queue would move that failure back onto the PR.
- Phase 3's generator is a one-time migration tool. After phase 4 it is
  deleted rather than kept as a second source of truth.
- Counts in §1 were measured at the head this draft was written on. Each
  phase re-measures its own numbers rather than quoting these.

## 17. Where this leads: the log is the build description

This document covers one namespace of the per-package log, `@inputs:`, and
it stops there on purpose. The end state it is built to reach is wider:

[`build-tool-language-rules.md`](build-tool-language-rules.md) specifies the
next step: language rules and toolchains as documented, changelogged units;
dependencies scanned from manifests; the `@recipe:` namespace; and BUILD
fronts rendered at build time, retired one language at a time.

- **Every change to a package's build facts is its own log file.** There is
  no single shared log and no hot file, so there is no contention: each
  update adds one new, content-named shard to that package's
  `CHANGELOG.d/`. Inputs (`@inputs:`), dependencies, outputs, tools and
  recipe steps (KILN07's `@recipe`) are all keys in that log.
- **Present state is replay plus compaction.** Tombstones record deletions,
  per-key chains detect concurrent edits, and compaction (derived today,
  §4.7; committed once the trusted-retention specification of §16 exists)
  keeps replay fast as logs grow.
- **BUILD files are generated, not committed.** At build time the tool
  replays a package's log, renders the BUILD front for the host
  (`BUILD`, `BUILD_windows`, or a `kiln 1` BUILD), and runs it from a
  private work directory, as KILN07's pilot already does for
  `go/bitset`. The 6,465 committed BUILD files then disappear from the
  repository, along with every merge conflict on them.

What that needs beyond this document, each as its own specification:

1. **Discovery from logs.** Today a package exists because a BUILD file
   exists. In the end state, a package exists because its `CHANGELOG.d/`
   holds a log with a recipe key. Discovery, the dependency graph and
   change selection must read the log rather than look for BUILD files.
2. **Recipe, dependency and output namespaces** (KILN07 `@recipe`
   generalized, plus `@deps:` and `@outputs:`), and the renderer from
   compacted state to each BUILD front.
3. **Migration:** a translator from each committed BUILD to a genesis
   shard (KILN00 M4), run per language, after which the BUILD file is
   deleted in the same change. During migration a package has exactly one
   carrier, a committed BUILD or a recipe log, never both.
4. **Compaction at scale:** the trusted-retention rules of §16, so long
   logs can be checkpointed and their old shards retired.

Constraints the end state MUST keep, whatever those specifications decide:

- A package's canonical root and graph key always come from the tool's own
  path traversal, never from shard content (the site draft's §3.4).
  Otherwise the `package` binding would check nothing.
- Retiring a package needs an explicit retire record and a
  consumer-missing report. Deleting a log must never silently delete a
  guard.
- No checkpoint may carry `@recipe` (commands that get executed) unless the
  tool can re-verify it itself on every run, per §16 (a)–(e).
- Generated BUILD files run with exactly the isolation the host actually
  qualifies. The KILN07/KILN05 sandbox is qualified on Linux/amd64 only;
  nothing here implies sandboxing on any other host.

The `@inputs:` slice comes first because it removes the most expensive
churn today (§1) and exercises every mechanism the end state needs (shards,
tombstones, conflicts, derived compaction, replay at base and head) on a small,
well-bounded set of facts.

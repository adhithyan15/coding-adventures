# ADJ-PACKAGES: importable rulebook packages

**Status:** Approved design, not implemented.
Owner approval 2026-12-22. Facts about today's code were checked at `origin/main`
`ffa2444fc9`.

Companion specs: [ADJ-ANNOTATIONS](ADJ-ANNOTATIONS.md) (author metadata) and
[ADJ-CONSENSUS](ADJ-CONSENSUS.md) (several rulebooks must agree). Each is proposed in
its own pull request, so a link resolves once that request merges. Overview:
[ADJ-OVERVIEW](ADJ-OVERVIEW.md).

## 1. Goal

Keep the ADJ language small. Domain content (facts, formulas, medical rulebooks,
vocabularies) will live in **packages** that a program imports by name, version and content
hash. The language knows how to import a package. It knows nothing about what is inside.

Non-goals for v1: a network registry, downloading, signing, semver range solving, and
more than one version of a package in one program.

## 2. Today

- `import "path"` is relative to the importing file. The CLI refuses anything that
  canonicalizes outside the **root program's directory** (`adj-lang-cli/src/lib.rs`,
  `FsProvider`). `adj-lang` itself does no I/O (`adj-lang/src/resolve.rs`, `ImportProvider`).
- All imported statements are spliced into one flat program. `use` binds a vocabulary,
  not a module.
- So a program outside the stdlib cannot import it. Many tests copy the files first:
  **379 test files** in `adj-lang-cli/tests` call `fs::copy`.
- Only 12 `import "../..."` lines exist in `.adj` files under `code/specs/data`.
- Content that would become packages, all under `code/specs/data/`: `adj-facts-stdlib`
  (723 `.adj` files, 2.6 MB of them, 27 subject directories), `adj-formula-stdlib`
  (331 files, 1.3 MB), `mycin-2026` (161 files).

## 3. What a package is

A directory with a manifest, `adj-package.json`, and the files the manifest lists.

```json
{
  "schema": "adj-package/1",
  "name": "facts/anatomy",
  "version": "0.1.0",
  "files": [
    "body-counts.adj",
    "brain-parts.adj"
  ],
  "modules": ["body-counts", "brain-parts"],
  "exports": {
    "body-counts": ["body_count/2"],
    "brain-parts": ["brain_part_function/2"]
  },
  "dependencies": {
    "facts/mathematics": "0.1"
  },
  "reexports": [],
  "annotations": {}
}
```

| Field | Rule |
|---|---|
| `name` | 2 or 3 segments `[a-z][a-z0-9-]{0,62}`, joined by `/`. The first segment is the namespace |
| `version` | `MAJOR.MINOR.PATCH`, digits only |
| `files` | every file in the package, as relative paths. Sorted by bytes, no duplicates. **The loader reads these and nothing else** |
| `modules` | importable entry points. Module `x` is the file `x.adj`, which must be in `files` |
| `exports` | per module, the `name/arity` pairs visible outside the package. Everything else is private. During migration only, `"*"` exports all |
| `dependencies` | name to version requirement (`"0.1"` means any `0.1.x`) |
| `reexports` | `{"package": "...", "names": ["f/2"]}` |
| `annotations` | opaque author data (ADJ-ANNOTATIONS) |

Unknown fields and duplicate JSON keys are errors. `adj-package.json` must not appear in its
own `files`.

**Why JSON and not TOML.** The repo's capability manifests, `cli-builder` specs and the
ADJ coverage manifest are JSON, and `bounded-json` is a small, depth-bounded,
zero-dependency parser that preserves duplicate keys so they can be rejected. TOML exists
(`toml-parser`) but would add the grammar toolchain to the trust path for no gain.

Tests, `*.query.adj` examples, README, BUILD and changelog are not listed in `files`
unless a consumer needs to import them. They do not affect the hash.

### 3.1 Content hash

```
entry_i  = sha256_hex(bytes of file i) + "  " + path_i + "\n"
listing  = "adj-package-v1\n" + entries sorted by path bytes
hash     = "sha256:" + sha256_hex(listing)
```

The hashed files are `adj-package.json` plus every file in `files`. Bytes are hashed exactly as
stored: no newline or Unicode normalization. The hash is not written inside the manifest.
It lives in lockfiles and `import "sha256:..."` lines.

Path rules, checked before any read: ASCII `[a-z0-9._-]` segments joined by `/`; no empty
segment, no segment starting with `.`, no leading `/`, no `\`. Lowercase only, so two paths
cannot collide on a case-insensitive disk. Maximum 4 segments.

## 4. Import syntax

```
import_decl = "import" STRING
            | "import" "package" STRING [ "module" STRING ] [ "version" STRING ] [ "as" IDENT ] ;
```

`package`, `module`, `version` and `as` are IDENT-matched literals, like the other
structural words, so no new reserved words.

```
import "helpers.adj"                                    % inside one package or program tree
import package "facts/anatomy" version "0.1"            % every exported module
import package "facts/anatomy" module "body-counts" version "0.1" as anat
import "sha256:9f2c...64hex"                            % a package by exact content
```

- `import "relative"` keeps its current meaning. Inside a package it may not leave the
  package root, and the target must be in `files`.
- `version` may be omitted when the importing package's manifest lists the dependency.
  A bare program with no manifest must write it.
- A string beginning `sha256:` must be exactly 64 lowercase hex digits after the prefix.
  Anything else is an error, never treated as a file name.
- `as` sets the local qualifier. The default is the last name segment (`anatomy`).
  Binding two different packages to one qualifier is an error; use `as`.
- Qualifiers and unqualified names see only the imports written by the current package or
  program tree, never what a dependency imports.
- **A program-tree relative import may not reach into a package root.** A file found under
  any `--package-root` is loaded only as a package, or it is an error. A package file's
  identity is `(package name, path)`, never a filesystem path, and imports inside a package
  are served only from that package's verified bytes. The check compares canonical paths.
- A root program that sits inside a package directory, such as a `*.query.adj`, imports
  that package with `import package`, never by relative path. There is no exception.
- A `sha256:` import written inside a package must still resolve to a declared dependency.

## 5. Resolution

### 5.1 Capability, not ambient access

`adj-lang` stays filesystem-free. It takes a second injected interface beside
`ImportProvider`:

```rust
pub trait PackageProvider {
    /// Read one package's manifest, at most `cap` bytes.
    fn read_manifest(&self, name: &PackageName, cap: u64) -> Result<Vec<u8>, ProviderError>;
    /// Read one file the library has already validated, at most `cap` bytes.
    fn read_file(&self, name: &PackageName, path: &PackagePath, cap: u64)
        -> Result<Vec<u8>, ProviderError>;
}
```

The library drives every read. It alone parses the manifest, validates each path before
asking for it, and passes as `cap` the smaller of the per-file limit and the program's
remaining byte budget. It reads each package once per compilation, computes the hash,
checks the version and the lock, and parses **the same in-memory bytes it hashed**. No
file outside `files` is ever requested or importable.

The CLI builds a filesystem provider only from explicit flags:

```
adj-lang-cli case.adj --package-root ./code/packages/adj --lock adj-lock.json
```

- `--package-root DIR` may repeat. Package `facts/anatomy` is read from
  `DIR/facts/anatomy/`. No directory listing is needed to resolve a name.
- If two roots contain the same name, that is an error. There is no precedence order.
- No default root, environment variable, home directory, cache or network.
- A `sha256:` import needs an index. In v1 the library uses the lockfile to map hash to
  name; a hash that the lockfile does not name is an error.
- Each root is its own read grant. `required_capabilities.json` says: read the program
  tree, the named package roots, and the named lockfile. No writes.

### 5.2 Lockfile

`adj-lock.json`, passed with `--lock` (default: beside the root program, a path the CLI
already has authority over).

```json
{
  "schema": "adj-lock/1",
  "packages": [
    { "name": "facts/anatomy", "version": "0.1.0", "hash": "sha256:9f2c...",
      "dependencies": ["facts/mathematics"] },
    { "name": "facts/mathematics", "version": "0.1.0", "hash": "sha256:41ab...",
      "dependencies": [] }
  ]
}
```

Any program with a package import needs a lockfile that pins the whole transitive set.
Only `adj-pack lock` writes it. The evaluating CLI never does.

The lockfile is untrusted input too. Unknown fields, duplicate keys and duplicate package
names are errors; it is capped at 1 MiB, must be a regular file and not a symlink, and each
entry's `dependencies` must equal that package's manifest. `adj-pack lock` refuses to write
through a symlink or onto a non-regular file, writes an exclusively created temporary file
and renames it into place, prints every hash that changed, and needs `--update` to replace
an existing pin. `adj-pack` reads packages through the same provider and library code as the
CLI.

### 5.3 Fail closed

| Condition | Error |
|---|---|
| Package import and no lockfile | `LockMissing` |
| Name not in the lockfile | `NotLocked` |
| Computed hash differs from the lock or the `sha256:` import | `HashMismatch` |
| Manifest name or version differs from what was asked | `IdentityMismatch` |
| No root has the package | `UnknownPackage` |
| Two roots have it | `AmbiguousPackage` |
| Two requirements that the locked version does not both satisfy | `VersionConflict` |
| Dependency imported but not declared in the importer's manifest | `UndeclaredDependency` |
| Listed file missing, not a regular file, or over a limit | `BadPackageFile` |
| Cycle between packages | `Cycle` |

No error falls back to another source. No partial program is evaluated.

### 5.4 `adj-verify`

`adj-verify` recompiles the program, so it takes the same `--package-root` and `--lock`
flags and resolves through the same library code; a lock or hash failure is a
verification failure. It re-runs the program and reads no saved trail, so it checks the
program against the lock it is given. It does **not** attest which packages produced an
earlier answer: to establish that, compare the `package` hashes in that answer with the
lock. Checking a saved trail belongs to a later proof-format design.

## 6. Namespaces

Splicing into one flat namespace stops at the package boundary. It stays inside one
package or one program tree.

**What is namespaced:** predicates and relations (name and arity), tables, formulas,
rulebooks, dictionaries. **What is not:** atoms and numbers. `hand`, `flu` and `usd` are
data and mean the same everywhere. Context names are atoms.

**Qualified names** use a new `::` token (a single `:` is already used by `head:`):

```
? anat::body_count(hand, $N)
```

- An unqualified name resolves to a local definition first. A local definition that has
  the same name and arity as an import is a `Shadowing` error, not a silent override.
- Otherwise it resolves if exactly one imported package exports it.
- If two export it, using it unqualified is `AmbiguousName`, listing both qualified forms
  and the files. Importing both is fine if nobody uses the bare name.
- A private name used from outside is `NotExported`.
- Qualified identity is `(package name, predicate, arity)`. Aliases are only spelling.
- **Re-exports** keep the original identity, so the same definition reached twice is one
  definition, not a conflict.
- **Adding clauses across packages:** the root program may add clauses to an imported
  predicate by writing the qualified head (`observe`, `contributes`, `rule`). A
  dependency package may not.
- `context_order` and `functional` declared inside a package apply to that package's
  predicates. Naming another package's predicate is an error. Two orders that together form
  a cycle are an error.
- `use <dictionary>` accepts a qualified dictionary name.

**What a package file may contain.** The rule is an allow list, applied to every statement
the parser can produce; anything not listed is rejected, including statement kinds added
later.

| Statement | In a package |
|---|---|
| `relate`, `rule`, `prior`, `contributes`, `interacts`, `uncertain`, `observe` | allowed; every predicate or conclusion it defines or changes must be owned by this package |
| `functional`, `context_order` | allowed, for this package's predicates only |
| `define`, `dictionary`, `rulebook`, `formulabook`, `table`, `statemachine`, `argument` | allowed, namespaced to this package; the same ownership rule applies to what they contain |
| `use`, `import` | allowed, within the rules of §4 |
| `?` query, range lookup, `let`, `symbol`, `constrain`, `solve`, `check`, `minimize`, `maximize` | **rejected**: these are the root program's business, and a package must not add output, bind root names or constrain the root's variables |

A package owns a predicate when it defines it and does not import it. A package with a
rejected statement fails to load.

Every citation and proof step from a package carries
`"package": {"name", "version", "hash"}`, taken from the file that defines the clause. A
clause the root program adds to an imported predicate carries none. This is identity, not a
rating.
[ADJ-CONSENSUS](ADJ-CONSENSUS.md) relies on these names and hashes to keep rulebooks
isolated and to refuse counting one twice.

Existing duplicate declarations that will surface when flat splicing stops: the
`meningitis_vocab` dictionary and the `bacterial_arm` / `viral_arm` rulebooks (copies in
`mycin-2026/lib`, `mycin-2026/cas/objects` and, for the vocabulary,
`mycin-2026/dictionary.adj`), and `physics_vocab` in `physics/energy-work.adj` and
`physics/mechanics-laws.adj` of the formula stdlib.

## 7. In the repo

```
code/packages/adj/facts/anatomy/
  adj-package.json
  required_capabilities.json     # []: data only
  BUILD                          # adj-pack verify + the package's tests
  README.md
  CHANGELOG.d/_meta.md
  body-counts.adj
  body-counts.query.adj
```

The path equals the package name under the root `code/packages/adj`, one version per
tree. A package is nested as `code/packages/adj/<ns>/<name>/`.

### 7.1 What the build tool does with this layout today

Checked at `ffa2444fc9` by reading `code/programs/go/build-tool` and by running it
(`--force --dry-run`) on a scratch repository holding only stub packages:

| Question | Result |
|---|---|
| Is a nested package discovered? | **Yes.** Discovery walks every directory until it finds a `BUILD` file |
| Does it build unchanged? | **No.** `adj` is not a registered language bucket, so the package is `unknown/<name>` and the run stops with `HASH_PACKAGE_FAILED "unknown/anatomy"`, exit 2 |
| Can two namespaces share a last segment? | **No.** The identity is the bucket plus the directory's base name, so `facts/mathematics` and `formulas/mathematics` fail with `DUPLICATE_PACKAGE_IDENTITY` |

A flat `code/packages/adj/<ns>-<name>/` layout would avoid the second problem but not the
first. So the layout stays nested, and **stage 0 includes a build-tool change** that must
land before any package is added under `code/packages/adj`:

- register `adj` as a package bucket, with its source inputs (`adj-package.json`, `*.adj`,
  `BUILD`, `required_capabilities.json`), so it can be hashed and change-detected;
- name an ADJ package by its whole path below `adj` (`adj/facts/anatomy`), not by the base
  name;
- declare each package's dependency on the Rust crates that provide `adj-pack` and the
  CLI, and the Rust toolchain (`# needs-toolchain: rust`), so CI can run its `BUILD`;
- cover all of the above in the build tool's own tests.

New tool `adj-pack` (arguments through `cli-builder`):

| Command | Does |
|---|---|
| `hash DIR` | print the content hash |
| `lock PROGRAM --package-root DIR` | write the lockfile |
| `verify DIR` | schema, path rules, every `.adj` under `DIR` listed or named `*.query.adj`, compiles, exports exist |

**Tests and pins.** In-repo tests do **not** commit lockfiles: every content edit would
change a hash, and concurrent PRs would collide on the same lines. A test helper runs
`adj-pack lock` into its scratch directory, then runs the CLI with the real verification
on. Each resolver failure in §5.3 has its own fixture with a committed, deliberately
wrong lock, as do a root `*.query.adj` inside a package and a relative import from outside
a package root into it. These checks run locally and in the affected package's own `BUILD`. This
design adds no check that runs on every pull request: no new CI job and no
`portfolio_checks.d` entry. Released versions pin hashes; while packages are `0.x` and unreleased, PRs
do not bump versions.

## 8. Migration

| Stage | Content | Done when |
|---|---|---|
| 0 | `PackageProvider`, manifest, hash, lock, namespaces, `adj-pack`, and the build-tool change in §7.1. No content moves | resolver and security tests pass |
| 1 | Pilot: `facts/optics` (2 files), then one directory with a `../` import | a program outside the tree imports it |
| 2 | One PR per facts directory, after its citation fixes have merged | `adj-facts-stdlib` is empty |
| 3 | `formulas/*`, one per subject directory | same |
| 4 | `medicine/meningitis` and other `mycin-2026` libraries. The Python drivers, `cas/` and boards stay where they are | |
| 5 | Remove old paths. A script, run locally, rejects `.adj` files re-created there; no new per-PR CI job | |

`medical-shorthand` is an application with its own runtime, not a package.

**Move PRs are move-only.** `git mv` with no content edits in `.adj` files, so history
follows and rename detection stays exact. The one exception: an `import "../..."` that
would leave its new package is rewritten to `import package`. Containment is never relaxed
to make a move pass. The same PR adds the manifest and updates:

- path constants in `adj-lang-cli/tests` (362 files name `adj-facts-stdlib`, 129 name
  `adj-formula-stdlib`): add one shared helper first, in its own PR;
- the `contracts-adj-stdlib` paths in `specs/data/ci-gates.json`;
- `code/scripts/adj_stdlib_*.py`, `build_adj_*_provenance.py`, and
  `adj-stdlib-coverage/manifest.json`;
- the changelog path in `.github/workflows/human-languages-books.yml`.

**In-flight citation PRs.** A directory moves only when no open PR touches it (check with
`gh pr list --json files` immediately before and after rebasing). Announce the directory
in the tracking issue. A PR that raced the move rebases with `git rebase`, and any file
it *added* under the old path is moved by hand; the stage 5 script finds misses.
The facts stdlib has one shared `CHANGELOG.d/` for all its directories, and the formula
stdlib one `CHANGELOG.md`. They stay put; new packages start their own sharded
changelog, and old entries are not split.

**Existing user programs.** `import "relative"` keeps working for their own files. A
program that imports a copy of a stdlib file keeps working on the copy. To use the
package, it replaces the copy with `import package`, adds a lockfile, and qualifies any
now-ambiguous names. No compatibility shim or old-path alias is provided.

## 9. Security

A package is untrusted input. A hash proves "these are the pinned bytes", not "these are
good".

| Risk | CWE | Control | Test |
|---|---|---|---|
| Path traversal in manifest or import | 22, 23 | path grammar in §3.1 applied before joining; names validated by the same grammar | `..`, absolute, `\`, NUL, `%2e`, overlong, mixed case |
| Symlinks and special files | 59 | refuse a symlink in any component under the root; open without following links and without blocking, then require a regular file by checking the opened handle | symlinked file, symlinked directory, FIFO, device |
| Check/use race | 367 | open once, read once, hash and parse the same buffer; check the opened handle, not the path. `std` has no `openat`, so a parent-directory swap stays possible; the hash pin means swapped content is rejected | provider that returns different bytes on a second call |
| Tampered content | 345, 494 | hash from the lockfile covers every file and the manifest | flip one byte; add, remove or rename a listed file |
| Dependency confusion | 427 | explicit roots, no precedence, ambiguity is an error, no network, lock names every transitive package | same name in two roots |
| Resource exhaustion | 400, 674, 776 | limits below; all checked while reading (`take(cap+1)`), not from `stat` | one over each limit, including the program-wide byte budget |
| Name hijack across packages | 349 | §6: no silent shadowing; the statement allow list; dependencies cannot extend others' predicates | dependency defines a root predicate |
| Output injection | 116, 117 | package text and annotations in JSON use the existing escaper; in `--explain` output and error messages they go through `cite_text`, which also neutralises bidirectional controls | quotes and newlines in name-adjacent strings |

Default limits, all host-configurable downward: manifest 1 MiB; file 4 MiB; 1024 files per
package; 64 MiB and 128 packages per program; JSON depth 16; the existing import depth
32. The existing 256-distinct-files limit applies per package, with 2048 per program.

Today's `FsProvider::load` reads with no size cap and no regular-file check. The planned
bounded-import fix should put the capped read in one function that both providers use.

The parser already bounds nesting depth (`MAX_RULE_DEPTH` in `adj-lang`); package files go
through the same parser, and a deeply nested package file is one of the tests.

`quote ... snapshot` pins still resolve through `--snapshots`. Packages do not ship page
snapshots in v1.

## 10. Decisions (owner, 2026-12-22)

1. **One package per subject**, not one `stdlib` package: smaller hashes, fewer
   conflicts, and it matches the move plan.
2. **Qualified names use `::`.** It is a new token, so it breaks no program.
3. **Only the root program may add clauses to another package's predicate.** A dependency
   may not. An `open` export may be added later if a real case needs it.
4. **`"*"` exports are allowed during the migration. Explicit export lists are required
   before `1.0.0`.**
5. **The layout is nested, `code/packages/adj/<ns>/<name>/`, if the build tool discovers
   it.** It does discover it, but cannot yet build it; §7.1 records the check and the
   build-tool change this needs.
6. **No flag runs a program despite a lock mismatch.** Re-run `adj-pack lock`.
7. **One version of a package per program in v1.**
8. **The math front ends stay built in.** They are parsers written in Rust, not ADJ
   content.

## 11. Implementation status

Nothing in this document is implemented. There is no `PackageProvider`, manifest
reader, lockfile, `import package`, `::` token, `adj-pack` tool or `code/packages/adj`
directory, and no content has moved. The counts and file references in §2, §6 and §7.1
describe the code as it was before any of this work. The tests in §5.3 and §9 are
requirements, not results.

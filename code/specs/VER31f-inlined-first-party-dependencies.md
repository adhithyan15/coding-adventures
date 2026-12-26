# VER31f — Shipping first-party dependencies inlined

| | |
|---|---|
| **Status** | r1, 2026-12-26: draft for owner review. Specification only. No gate, workflow or package change lands with it. |
| **Amends** | [VER31](VER31-tiered-release-standard.md) §5: F8 on the tree; new checks F8c–F8f on the artifact. [VER31a](VER31a-registry-publishing.md) §2.4: the disclosure names what is inlined. |
| **Implements** | [VER31d](VER31d-typescript-contract-package-releases.md) §4.3 (approved: "a published package MUST NOT declare any runtime dependency, first-party included", with first-party code inlined at pack time). This spec says how. |
| **Meets** | [REPO01](REPO01-extract-human-languages.md) step 1d, "Publishing with first-party dependencies inlined", whose requirements are restated in §3 and each mapped to a check. |
| **First lane** | TypeScript (npm). Other lanes reuse the record and the checks; their pack steps are later work (§9). |
| **First packages** | `paint-vm-svg` (inlining `paint-vm`, `paint-instructions`, `pixel-container`), then the VER31d implementations (inlining their contracts). |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Why

The owner's rule (recorded as REPO01 decision 7): "Packages can depend on each other's sources. But when we go
to publish, the sources have to be inlined ... compromising one package cannot compromise everything
that depends on it."

If `paint-vm-svg` declared `"@coding-adventures/paint-instructions": "^0.2.0"`, the registry would
choose the bytes of `paint-instructions` at install time. A later malicious or broken release of
`paint-instructions` would then reach every installation of `paint-vm-svg` without `paint-vm-svg`'s
gate ever seeing it. Inlining removes that path: the artifact carries the exact bytes of every
first-party package it runs, built from the same signed commit, and asks the registry for nothing.

VER31d §4.3 adopted the rule. This spec is the mechanism and the checks that keep it honest. They
fail closed, as the rest of VER31 does.

## 2. Terms

- **First-party package**: a package whose source is in this repository and whose registry name is
  listed in `code/assumptions/first-party-names.json` (§4.1).
- **Closure** of a package *P*: the first-party packages *P* depends on at runtime, transitively,
  read from the manifests at the signed tag. Development dependencies are not followed: they do not
  ship.
- **Inlining**: copying each closure member's runtime files into *P*'s artifact, and rewriting
  every import of a member's registry name into a relative path to its copy.
- **Residual reference**: anything left in a shipped file that would make a runtime or a package
  manager resolve a first-party package by its registry name.

## 3. Requirements (from REPO01 1d) and where each is met

| # | REPO01 requirement | Met by |
|---|---|---|
| R1 | The tree may keep first-party source dependencies, but no third-party runtime dependency. | F8 on the tree, §4.2 |
| R2 | The artifact ships each closure member's built output, from the same tagged commit, with imports rewritten to relative paths; the shipped manifest declares no dependency. | Pack step §5, F8b (unchanged) |
| R3 | Inlining is reproducible: the gate re-runs it from the tagged tree and requires identical bytes. | F8c, §6 |
| R4 | Inlining is recorded in `inlined.json` (name, path, commit, SHA-256 of every file), checked against the rebuild. | F8d, §6 |
| R5 | No residual reference, with a negative control that plants one. | F8e, §6 |
| R6 | Each inlined package meets the floor itself (F1–F3, F5) at the tagged commit, with its 1b evidence. | F8f, §6 |
| R7 | The security review covers inlined files, with a falsification test for a missing one. | F4 (unchanged scope rule), §7 |
| R8 | The disclosure names the closure, says it is inlined, and at which commit. | VER31a §2.4 amendment, §8 |
| R9 | Inlined code does not rely on identity across package boundaries, kept so by a test. | §5.4 |
| R10 | A script lists every package that inlines a given package at a given commit. | §6.5 |

## 4. The tree

### 4.1 The first-party name list

`code/assumptions/first-party-names.json` lists every registry name this repository may publish,
with the repository path of its source:

```json
{
  "version": 1,
  "npm": {
    "@coding-adventures/paint-instructions": "code/packages/typescript/paint-instructions",
    "@coding-adventures/paint-vm": "code/packages/typescript/paint-vm"
  }
}
```

The file is append-only in review. Adding a name is part of the PR that first makes the package
releasable. A name whose path does not exist at the tag is a refusal, and so is a path outside
`code/packages/<lane>/`.

### 4.2 F8 on the tree (amended)

F8 changes from "zero runtime dependencies" to:

> Zero **third-party** runtime dependencies. Every runtime dependency in the manifest is a
> first-party package: its name is in the first-party list, and its specifier is a source
> dependency inside this repository (`file:../<dir>` for npm) that resolves to the listed path.

A runtime dependency is a refusal when:
- its name is not in the list;
- its specifier is a registry range, a URL or a git reference;
- its `file:` path resolves anywhere other than the listed path.

A dependency cycle in the closure is also a refusal.

## 5. The pack step (TypeScript)

### 5.1 Preconditions

Each closure member, and *P* itself, MUST be packageable before it can be inlined:
- an ES module (`"type": "module"`);
- built to `dist/` by its own build;
- a `files` list naming only its runtime output;
- a `main` (or a single-entry `exports`) inside `dist/`.

Several candidates fail this today: the paint chain's `main` is `src/index.ts`. Making each package
packageable is its own change, with its own review, before its first release.

### 5.2 Layout

The artifact keeps npm's `package/` root. Each closure member *M* is copied to
`package/inlined/<M's directory name>/`. Only *M*'s runtime files are copied: what its `files` list
selects from its own built output, at the same commit, built by the same toolchain.
*M*'s `package.json` is not copied. The root `package.json` is the only manifest in the artifact, and
its `"type": "module"` governs every inlined file. A member whose module type differs from *P*'s is a
refusal.

### 5.3 The rewrite

In every shipped `.js`, `.mjs`, `.d.ts` and `.d.mts` file, *P*'s and each member's, a module
specifier that equals a closure member's registry name, or that name followed by `/`, is replaced
with the relative path from that file to *M*'s entry point, or to the named sub-path, inside
`inlined/`.

A specifier is a string literal in exactly one of these positions:
- `from "<name>"`;
- `import "<name>"`;
- `import("<name>")`;
- `require("<name>")`;
- in a declaration file, `import("<name>")` inside a type.

A specifier anywhere else, such as a computed one, is not rewritten, and §6.3 then refuses the
artifact.

### 5.4 One copy per package, and no identity across copies

Two packages that both inline *M* each carry their own copy. A consumer that installs both gets two
module instances of *M*. Inlined code therefore MUST NOT rely on identity across package boundaries:
- no `instanceof` on another package's classes;
- no shared module-level singletons or registries;
- no `unique symbol` or `WeakMap` keys passed between packages.

The test that keeps this true for the paint chain builds a scene with one copy of
`paint-instructions` and renders it through a separately loaded copy of `paint-vm-svg`, using two
packed artifacts. Every inlining package has an equivalent test, run against packed artifacts, not
the tree.

## 6. Gate checks on the artifact

All run on the artifact as uploaded, after F8b has confirmed that the shipped manifest declares no
dependency.

### 6.1 F8c: inlining is reproducible

The gate checks out the signed tag in a clean directory and builds *P* and every closure member with
their own locked toolchains. It runs the pack step itself, and requires the resulting `inlined/`
tree and every rewritten file to be **byte-identical** to the artifact's. Any difference, including
an extra or a missing file, is a refusal, and the report names the first differing path.

### 6.2 F8d: the record matches

The artifact carries `package/inlined.json`:

```json
{
  "version": 1,
  "commit": "<40-hex tag commit>",
  "packages": [
    {
      "name": "@coding-adventures/paint-vm",
      "path": "code/packages/typescript/paint-vm",
      "files": { "inlined/paint-vm/index.js": "<sha256>" }
    }
  ]
}
```

The gate requires all of the following:
- `commit` is the signed tag's commit;
- `packages` is exactly the closure computed from the tag;
- every `path` matches the first-party list;
- every file under `inlined/` appears in exactly one `files` map, with its SHA-256;
- no listed file is missing.

The record is data, never instructions: the gate reads it only to compare.

### 6.3 F8e: no residual reference

Every shipped text file is scanned for a residual reference: any string literal equal to a
first-party registry name, or beginning with one followed by `/`, in any position, including ones
§5.3 does not rewrite. The scan is deliberately wider than the rewrite. A specifier the rewrite
missed is a refusal, not a silent install-time fetch.

The negative controls plant one each of:
- a bare `import`;
- a dynamic `import()` with a literal;
- a `require`;
- a declaration-file `import("…")` type;
- a sub-path import (`"<name>/x"`).

The scan must refuse every one.

### 6.4 F8f: each inlined package meets the floor

For every closure member, at the tagged commit, the gate requires the following:
- F1–F3 and F5 pass for that package, as if it were being released;
- its validation evidence is present: for REPO01's packages, the Phase 1b record; otherwise, the
  same F5 suites VER31d §4.2 requires.

Inlining a package that could not be released on its own is a refusal. The report lists the
members and the check each passed.

### 6.5 Who inlines what

`code/scripts/inlined_by.py <name> <commit>` reads the `inlined.json` of every released artifact the
gate has recorded, and lists every release that inlines the named package at or before that commit.
When a fix to *M* must reach consumers, this is the list of packages to re-release, each through its
own gate.

## 7. F4: the review covers what ships

No rule changes. F4 already requires the security review to cover every file in the built artifact,
so the inlined files are in scope automatically. The falsification suite gains one case: an
artifact whose inlined file is missing from `security-review.json` must be refused.

## 8. VER31a §2.4: the disclosure

The disclosure already names the first-party closure and each member's tier. It now also states, for
each member:
- that it is inlined;
- the commit it was built from;
- the SHA-256 of its `inlined.json` entry.

The gate checks that the disclosure block is byte-equal to one generated from `inlined.json`.

## 9. What this does not do

- **Other lanes.** Cargo, Go, Python and the rest keep the tree rule (§4.2) unchanged in meaning.
  Their pack steps (vendoring a path crate, for example) are separate amendments. Until a lane has
  one, a first-party runtime dependency in that lane is still a refusal at release time.
- **Deduplication.** Two packages ship two copies of a shared dependency (§5.4). That is the cost of
  isolation, and it is accepted.
- **Licences.** Every package this spec names declares `"license": "MIT"` and falls under the
  repository's root `LICENSE`, so an inlined copy needs no notice beyond the one *P* already ships.
  The pack step MUST refuse to inline a member whose `license` differs from *P*'s, until a rule for
  shipping another notice exists.

## 10. Order of work

Each step is its own pull request with tests and at least one negative control.

1. This spec, owner review.
2. `first-party-names.json` with the paint chain and the VER31d packages, and F8's tree rule in
   `release_gate.py` (§4).
3. The pack step as a standalone tool (`code/scripts/inline_pack.py`): the closure, the copy, the
   rewrite and `inlined.json`, as pure functions over an injected file view, with property tests.
   For example: rewriting is idempotent, and every rewritten specifier resolves inside the artifact.
4. F8c–F8f in the gate, each with its negative controls (§6), run as a dry run against a packed
   `paint-vm-svg`.
5. Packaging the paint chain (§5.1), then the two-copies identity test (§5.4).
6. `inlined_by.py` and the disclosure generator (§6.5, §8).

Nothing is published by any of these steps. First publication stays with the owner (VER31 §9.3).

## 11. Open questions for the owner

- **Q1.** Should *P* be allowed to inline a member at a *different* commit, for example a contracts
  package pinned at its last release? This draft says no: one signed commit for everything that
  ships, which is what makes F8c a single rebuild.
- **Q2.** Should `inlined/` keep each member's `README.md` and `CHANGELOG.d/`, so a reader of the
  artifact can see what each copy is? This draft ships runtime files only.

## 12. Change record

- r1, 2026-12-26: first draft.

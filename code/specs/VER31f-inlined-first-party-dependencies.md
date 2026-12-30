# VER31f — Shipping first-party dependencies inlined

| | |
|---|---|
| **Status** | r4, 2026-12-30. Draft for owner review. Gate, workflow and package changes require separate implementation PRs. |
| **Amends** | [VER31](VER31-tiered-release-standard.md) §5: F8 on the tree, F8b on the artifact, F4's required set; new checks F8c–F8g; a new `rebuild` job beside `gate`, `judge` and `attest`. [VER31a](VER31a-registry-publishing.md) §2.3 (the first-party name map gains `path`) and §2.4 (the disclosure names what is inlined). |
| **Implements** | [VER31d](VER31d-typescript-contract-package-releases.md) §4.3 (approved: "a published package MUST NOT declare any runtime dependency, first-party included", with first-party code inlined at pack time). This spec says how. |
| **Meets** | [REPO01](REPO01-extract-human-languages.md) step 1d, "Publishing with first-party dependencies inlined". Its requirements are restated in §3, each mapped to a check. |
| **First lane** | TypeScript (npm). Other lanes reuse the record and the checks; their pack steps are later work (§11). |
| **First packages** | `paint-vm-svg` (inlining `paint-vm`, `paint-instructions` and `pixel-container`), for an artifact-only dry run. The directed-graph contract package and adjacency implementation remain the first REPO01 package-role pilot. |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Why, and the threat model

The owner's rule (recorded as REPO01 decision 7): "Packages can depend on each other's sources. But
when we go to publish, the sources have to be inlined ... compromising one package cannot compromise
everything that depends on it."

If `paint-vm-svg` declared `"@coding-adventures/paint-instructions": "^0.2.0"`, the registry would
choose the bytes of `paint-instructions` at install time. A later malicious or broken release of
`paint-instructions` would then reach every installation of `paint-vm-svg`, without `paint-vm-svg`'s
gate ever seeing it.

Inlining closes that path. The artifact carries the exact bytes of every first-party package it runs,
built from the same commit. It asks the registry for nothing.

**What inlining contains:**
- a registry-side compromise of a dependency *M*: a stolen publish token, a hostile later release,
  or a name taken over;
- a tampering uploader;
- a compromised `gate` runner.

**What it does not contain**, and what does:

| Threat | Contained by |
|---|---|
| A malicious commit to *M* in this repository. Every member is built from the same commit, so it ships. | F4: the review covers each member (§8). |
| A malicious compiler or devDependency pinned by a reviewed lockfile. It reproduces deterministically, so F8c passes it. | F4 review of the lockfile. |
| A compromised copy of *M* that the consumer separately loads into the same JavaScript realm. It can tamper with globals and built-ins directly. | Nothing here. §5.5 keeps *P* from inviting it in. |

Every check below fails closed, as the rest of VER31 does. The containment does not rest on any
single check. It rests on three:
- an **allowlist** of what any shipped file may resolve (F8e, F8f);
- a **whole-artifact** reproducible rebuild in a separate job (F8c);
- an **observed** install against canaries (F8g).

Each is designed on the assumption that the others can fail.

## 2. Terms

- **First-party package**: a package whose source is in this repository and whose registry name is
  in the first-party name map (§4.1).
- **Closure** of a package *P*: the first-party packages *P* depends on at runtime, transitively.
  It is read from the manifests at the verified commit, following `dependencies`. A first-party name
  in any of these is a refusal:
  - `peerDependencies`: inlining would break the peer's shared-instance meaning;
  - `optionalDependencies`;
  - `bundleDependencies`/`bundledDependencies`.

  A dependency cycle is also a refusal.
- **Inlining**: copying each closure member's runtime files into *P*'s artifact, and rewriting each
  import of a member's registry name into a relative path to its copy.
- **Verified commit**: the commit the signed tag names, which every job checks out by SHA. Jobs never
  check out the tag name (VER31).

## 3. Requirements (from REPO01 1d) and where each is met

| # | REPO01 requirement | Met by |
|---|---|---|
| R1 | The tree may keep first-party source dependencies, but no third-party runtime dependency. | F8 on the tree, §4.2 |
| R2 | The artifact ships each closure member's built output from the same commit, with imports rewritten to relative paths. The shipped manifest declares no dependency. | Pack step §5; F8b amended, §6.1 |
| R3 | Inlining is reproducible: the gate re-runs it and requires identical bytes. | F8c, §6.2 (whole artifact, separate job) |
| R4 | Inlining is recorded in `inlined.json` and checked against the rebuild. | F8d, §6.3 |
| R5 | No residual reference, with negative controls that plant one. | F8e and F8f (allowlists), §6.4–§6.5; F8g (observed), §6.6 |
| R6 | Each inlined package meets the floor itself. | §7 |
| R7 | The security review covers inlined files. | F4, §8 |
| R8 | The disclosure names the closure, says it is inlined, and gives the commit. | §9 |
| R9 | Inlined code does not rely on identity or shared state across copies, kept so by a test. | §5.5 |
| R10 | A script lists every release that inlines a given package. | §6.7 |

## 4. The tree

### 4.1 The first-party name map

VER31a §2.3 already defines `code/assumptions/first-party-names.json`: lane, registry, name, and
expected owner or trusted-publisher identity, with changes under CODEOWNERS review. This spec adds
one field, `path`: the repository directory of the package's source. Both specs are amended together.
There is one file, with one schema.

The gate checks the map as follows. Each rule is a refusal when broken:
- The map is read from `main` at judge time and also from the verified commit, and the two MUST be
  equal.
- No entry may be removed or remapped relative to the map of any earlier released tag.
- The mapping MUST be one-to-one in both directions, name to path and path to name.
- Each path MUST be under `code/packages/<lane>/` and reached without following a symlink.
- The `name` in the `package.json` at each path MUST equal the entry's name.
- Names MUST be lowercase and inside the `@coding-adventures` scope.
- A new entry MUST NOT collide with an existing one after case folding and removal of `-`, `_` and
  `.`. This rule is against look-alike names.

### 4.2 F8 on the tree (amended)

F8 changes from "zero runtime dependencies" to:

> Zero **third-party** runtime dependencies. Every key in `dependencies` is a first-party name from
> the map. Its specifier matches `^file:\.\./[a-z0-9][a-z0-9-]*$` and resolves, without following
> any symlink, to the mapped path.

Anything else is a refusal. That includes:
- registry ranges;
- `npm:` aliases;
- `file:` tarballs;
- `link:` and `workspace:` specifiers;
- URLs and git references;
- a path to any directory other than the mapped one.

**Development dependencies.** A first-party package in `devDependencies` MUST also be a `file:`
source dependency under the same rule. A first-party devDependency taken from the registry runs in
the build, so a compromised copy could write into `dist/`.

The graph MUST also satisfy the package roles in VER31d and VER37. A library
may depend on contracts. A composer is the boundary that names concrete
implementations. Closure qualification checks the source graph before inlining,
including implementation and contract roles. Inlining grants no additional
source dependency edges.

Protected tooling verifies the first-party edges in the checkout, manifests
and lockfiles. Each runtime and development resolution record MUST identify
the exact mapped working-tree source at the verified commit. Refuse a missing
or inconsistent lock record, an alias, a registry copy, a different source
path, or a link whose final real path does not equal the mapped path. Apply
the check again to the module tree each build will use. The controlled build
MUST resolve first-party names from that checked tree. Matching artifact
bytes do not substitute for matching source-resolution evidence.

## 5. The pack step (TypeScript)

### 5.1 Preconditions

Each closure member *M*, and *P* itself, MUST be packageable before it can be inlined:
- it is an ES module (`"type": "module"`);
- it is built to `dist/` by its own build;
- its `files` list names only runtime output;
- its public runtime entry points and declared type entry points name built
  files under `dist/`. This lane accepts literal root and subpath exports,
  with explicit `import` and `types` targets where supplied. Wildcards and
  fallback arrays are refused. A declared runtime export that points to source
  is refused in the packed manifest; source checkout links retain their
  reviewed entry points until their consumers can build against a compiled one;
- its `license` equals *P*'s;
- it ships no source maps (§5.4).

Several candidates fail this today; for example, the paint chain's `main` is `src/index.ts`. Making
each package packageable is its own change, with its own review, before its first release.

### 5.2 Layout

The artifact keeps npm's `package/` root.

`package/inlined/<M's directory name>/` mirrors *M*'s package root as *M*'s `files` list selects it.
For example, *M*'s `dist/index.js` becomes `inlined/paint-vm/dist/index.js`. Nothing is flattened.

The artifact MUST contain:
- exactly one `package.json`, at `package/package.json`;
- no path segment named `node_modules`;
- no `binding.gyp` or other `*.gyp` file (npm runs `node-gyp rebuild` for one at install).

**Only reviewed file types ship.** A file is allowed only with one of these extensions:
- `.js`, `.mjs`, `.d.ts`, `.d.mts`;
- `.json`, as data only;
- `.md`;
- the licence file.

Everything else is a refusal until a later amendment allows its type: `.cjs`, `.node`, `.wasm`,
`.map`, `.sh`, an extensionless file, and so on.

Paths that differ only by case, or only by Unicode normalization (NFC/NFD), are a refusal, because
they extract to one file on macOS and Windows. Refuse reserved Windows
device names, including when followed by an extension, final dots or
spaces in a segment, and aliases on the supported extraction and launcher
platforms. The tar layer's existing refusals (symlinks, hard
links, devices, duplicate paths) are a precondition and are not restated here.

### 5.3 The shipped manifest

The pack step **generates** the shipped `package.json` from the tree's. It keeps only these keys:
- `name`, `version`, `license`, `type`, `description`;
- `repository`, `homepage`, `bugs`, `keywords`, `author`;
- `engines`, `sideEffects`;
- `main`, `types`, `exports`, `files`;
- a validated `bin` map for a package with a command-line entry point.

It drops every other key. That includes:
- `scripts` (lifecycle scripts run at the consumer's install);
- `imports` (an `imports` target may be a bare package name);
- `browser` (bundlers honour its object maps);
- `gypfile`, `os`, `cpu`;
- `overrides`, `workspaces`, `publishConfig`;
- every dependency key.

The protected release profile identifies expected command names and platforms.
The judge compares the manifest's command keys with that profile before
scheduling their installed-launcher checks.

For `bin`, the pack step accepts a literal object from the root manifest.
Each command name MUST match `^[a-z0-9][a-z0-9-]*$`. Each target MUST name a
regular, packed `.js` or `.mjs` file under `dist/` with an executable mode
and a first line of `#!/usr/bin/env node`. The path is a canonical POSIX
relative path, with an optional leading `./`. It has no empty, dot or parent
segments after removing that prefix. Names and paths are subject to the
artifact's existing collision and symlink checks. The pack step MUST refuse an
invalid entry rather than silently remove it. It never copies another
package's `bin` map. npm creates the consumer's launcher from the validated
map during installation. The executable target is scanned and independently
reproduced like every other shipped runtime file.

### 5.4 The rewrite

The rewrite parses every shipped `.js`, `.mjs`, `.d.ts` and `.d.mts` file with the same real
ECMAScript/TypeScript parser F8e uses (§6.4). It edits only the source range of a module-specifier
node.

A specifier is rewritten when its decoded value equals a closure member's registry name, or that
name followed by `/<sub-path>`. It becomes the relative path from the file
to the corresponding packed entry point. Resolve an imported subpath against
the member's declared public export map, using the packed JavaScript target
for runtime input. For declarations, select the corresponding type target
when supplied and preserve valid TypeScript/NodeNext relative import spelling.
An import for an absent export or absent compiled target is a refusal.
Exercise both declarations and runtime targets from the isolated consumer.

These are refusals, not rewrite targets:
- `declare module "<name>"`;
- `/// <reference types="<name>">`;
- any non-literal argument to `import()`.

No source map or declaration map is built or shipped, and no shipped file contains
`sourceMappingURL`. Maps leak build paths, can list `../node_modules/@coding-adventures/...` in
`sources`, and can point developer tools at a remote URL.

### 5.5 One copy per package, and no shared state across copies

Two packages that both inline *M* each carry their own copy. A consumer that installs both gets two
module instances of *M*. Inlined code therefore MUST NOT rely on identity across package
boundaries, and MUST NOT create shared state that another copy could reach. In particular, it MUST
NOT:
- use `instanceof` on another package's classes;
- keep module-level singletons or registries;
- pass `unique symbol` or `WeakMap` keys between packages;
- call `Symbol.for` or `Symbol.keyFor`;
- read or write properties of `globalThis`, `global`, `self` or `window` other than standard
  built-ins;
- mutate any built-in or prototype;
- key shared state on a string that another copy could also compute.

The last group matters because the natural "fix" for a failing identity test is
`globalThis[Symbol.for(...)]`. That fix hands a co-installed, compromised copy of *M* a channel into
*P*'s.

The gate enforces these rules with the F8e parser, with negative controls. Each inlining package also
has a test against **packed artifacts**, not the tree:
- It builds a value with one copy and consumes it with another. For the paint chain: a scene built
  with one copy of `paint-instructions`, rendered through a separately loaded `paint-vm-svg`.
- It adds a hostile case: a co-installed, different copy of *M* that writes `globalThis` and
  `Symbol.for` keys MUST NOT change *P*'s output.

## 6. Gate checks on the artifact

### 6.0 Where each check runs

VER31 splits a release into jobs:
- `gate` runs package and devDependency code, and builds the artifact;
- `judge` runs no package code, and alone produces the trusted `gate.json`;
- `attest` mints attestations for judged bytes only.

A rebuild needs the compiler, so neither existing job can do it. If `gate` rebuilt, the environment
that made the artifact would also make its "independent" copy. If `judge` rebuilt, devDependency code
would run in the only trusted job. This spec therefore adds one job:

- **`rebuild`**:
  - grants `contents: read`;
  - runs on a fresh runner and downloads no artifact;
  - checks out the verified commit;
  - runs with Node and npm pinned (`toolchain-pins.json`) and `npm ci --ignore-scripts`;
  - sets `SOURCE_DATE_EPOCH`, `TZ=UTC`, `LC_ALL=C` and a fixed umask;
  - builds in a path-independent location.

  It builds *P* and every closure member, and uploads only their build outputs, with a manifest of
  digests.
- **`judge`** runs the pack step itself (`inline_pack.py`: pure functions, Python standard library,
  over an injected file view) on the `rebuild` job's outputs. It then runs F8b–F8f. The parser that
  F8e, F8f and §5.5 need runs as a pinned, vendored, reviewed tool. It is a bucket-(c) tool in
  VER31's terms, not package code.
- **`observe`** runs F8g in its own fresh job (§6.6). Protected-base
  instrumentation supervises the untrusted installation and executable in a
  restricted child. That child cannot control the observer or write its
  evidence. The judge authenticates the protected observer's receipt and
  verifies its bound inputs.

A package that does not reproduce under these conditions is not releasable. It is not exempted, and
no difference is normalized away.

### 6.1 F8b: the shipped manifest (amended)

The shipped manifest's dependency keys MUST be absent or empty. They are no longer compared to the
tree's, which now carries `file:` dependencies.

The judge also does the following:
- It parses the shipped `package.json` and refuses duplicate keys.
- It refuses any key outside the §5.3 allowlist.
- It refuses any `main`, `types` or `exports` target that is not a `./` path naming a file present in
  the artifact.
- It checks every `bin` name, target, executable mode and shebang under §5.3.
- It requires the shipped `package.json` to be byte-identical to the one the pack step generates.

### 6.2 F8c: the whole artifact is reproducible

The judge compares three things:
- its own pack output;
- the `rebuild` job's file set, packed;
- the uploaded artifact.

**All regular files are compared:** paths, bytes and modes. There may be no extra and no missing
path. Preferably the comparison is the full `.tgz` digest, produced by a pinned, deterministic packer.
Gate-generated files (§9) are compared to their own generated forms.

Any difference is a refusal, and the report names the first differing path. No normalization is
applied: not line endings, not ordering, and source maps are not stripped (none ship, §5.4).

F8c defeats a tampering uploader and a compromised `gate` runner. It does not defeat a malicious
compiler or devDependency pinned by a reviewed lockfile, which reproduces faithfully. That residual
risk is stated in every release's notes.

### 6.3 F8d: the record matches

The artifact carries `package/inlined.json`. The judge generates the expected record from the
verified commit and the rebuild, in canonical form:
- UTF-8;
- sorted keys;
- no insignificant whitespace;
- `packages` sorted by `name`.

The record holds:
- `commit`: the verified commit;
- for each member:
  - its `name`;
  - its `path`;
  - its tree digest at that commit;
  - `files`: canonical POSIX paths under `inlined/<dir>/`, each with its SHA-256.

`files` keys are unique after case folding and NFC normalization.

The artifact's copy MUST be byte-identical to the generated one. It is never parsed, except to name
the first difference. Nothing downstream reads an artifact's `inlined.json`: `inlined_by.py` and the
disclosure read only the judge's trusted `gate.json`.

### 6.4 F8e: every specifier resolves inside the artifact (allowlist)

The judge parses every shipped `.js`, `.mjs`, `.d.ts` and `.d.mts` file with the pinned parser. Regular
expressions and heuristic tokenizers are not acceptable here. For every module specifier, it decodes
the literal, escapes included, and allows only two forms:
- `node:<builtin>`, from a pinned list;
- a relative specifier (`./` or `../`). Resolved against the file's own path, with POSIX
  normalization and no case folding, it MUST name a regular file in the
  artifact, under `package/`. Decoded specifiers use slash-separated paths.
  Refuse encoded URL segments, backslashes, queries, fragments and
  noncanonical aliases before any path comparison. The pinned, inert Node
  and TypeScript resolution checks MUST agree with the archive comparison,
  including the declaration's source-to-built extension mapping. An unknown
  or ambiguous resolution is a refusal.

Everything else is a refusal:
- a bare specifier;
- a `#` specifier;
- an absolute path;
- a URL (`file:`, `data:`, `http(s):`);
- a case variant;
- a relative path that climbs out of `package/`.

Note that `"../../paint-vm/dist/index.js"`, from inside `node_modules/@coding-adventures/paint-vm-svg/`,
would reach the registry copy. That is why every relative specifier is resolved, not just checked for
a leading `./`.

In declaration files the rule covers all of these forms:
- `import` and `export … from`;
- `import("…")` types;
- `import x = require("…")`;
- `/// <reference types=… path=…>`;
- `declare module "…"`.

**Dynamic resolution is refused outright.** These are refusals:
- an `import()` whose argument is not a single string literal satisfying the rule above;
- any reference, by any spelling or property access, to:
  - `require`, `createRequire`, `module.require`, `require.resolve`;
  - `import.meta.resolve`;
  - `Module` or `_load`;
  - `process.dlopen`, `process.binding`, `process.mainModule`;
  - `eval`, or the `Function` constructor;
  - `WebAssembly` compilation or instantiation.

### 6.5 F8f: no first-party name survives anywhere (defence in depth)

This check is independent of the parser. The judge refuses any shipped file whose raw bytes contain,
case-insensitively, the first-party scope token `coding-adventures/`. Only these are exempt:
- the root `package.json`'s `name` value;
- `inlined.json`;
- the gate-generated disclosure files.

Each exempt file is compared byte-for-byte to its generated form. This catches what a parser bug
would miss, such as a name in a string table or a comment that later code evaluates.

The negative controls for F8e and F8f together plant, one at a time, each of these:
- a bare import of a first-party name, and of an undeclared third-party name;
- a dynamic `import()` with a literal, and one with a computed argument;
- `require`, `createRequire`, `import.meta.resolve` and `eval`;
- a `.d.ts` `import("…")` type, and a `/// <reference types=…>`;
- a sub-path import;
- a relative climb-out;
- a case variant;
- a `\u`-escaped name;
- a `#` import;
- a `file:` URL;
- a `.wasm` file and a `.cjs` file;
- a `scripts.postinstall` and an `imports` map in `package.json`;
- invalid `bin` entries, covering an external target, a missing target, a
  non-JavaScript target, a wrong or missing shebang and a non-executable mode;
- a nested `package.json`;
- a `node_modules` directory.

Each MUST be refused, and the report MUST name the check that refused it.

### 6.6 F8g: the install is observed

The checks above read the artifact. F8g watches it run:

1. The `observe` job installs the packed tarball with `--ignore-scripts` into a fresh project. That
   project's `node_modules` holds a **canary** package under each other
   first-party name. Test case variants in separate installations on
   filesystems where the names collide. Each canary records and throws when
   loaded or resolved. The npm registry configuration points at an empty
   registry.
2. *P*'s packed-artifact tests then run under a Node resolve hook. The hook refuses any resolution
   that lands outside the artifact, other than `node:` built-ins.

A canary hit, or a resolution outside the artifact, is a refusal. The job
records tarball and installed file-set digests, platform and pinned
toolchain, protected observer and policy identities, exercised entry points
and verdict. The judge accepts the authenticated receipt only for the bytes
it reproduced and approved and the protected identities it expected.

Use [VER31d §5.2–§5.4](VER31d-typescript-contract-package-releases.md#52-arming)
and the independent [VER35d §3](VER35d-required-capability-floor.md#3-qualified-follow-up)
handoff. Arm the protected observer before candidate or dependency
initialization and follow the entire candidate process tree through launcher
and subprocess boundaries. Verify this continuity independently. Candidate
tests cannot decide whether observation is complete or create its receipt.
A missing arm marker, unresolved operation, partial run or unproven tooling
identity leaves the corresponding check unrun and the artifact unqualified.
Neither the candidate installer nor the command receives registry write,
repository write or attestation credentials.

For every command the protected profile requires, the check MUST invoke its installed npm
launcher. Exercise stdout, stderr and status for a success, a usage refusal
and an operation refusal, including Linux symlink and Windows launcher
behavior for packages that support both platforms. The doc-shard acceptance
fixture runs the installed `doc-shard-cli` command from the
`doc-shard-composition` artifact. This composer owns and justifies the CLI
Builder implementation closure under VER37 R5/R6. Its document operations
are wired through contracts, and its public types expose only those
contracts. The fixture binds a root and registered plans in a separate
checkout.
Invoke the launcher from an unrelated working directory, then check that an
absent binding and an out-of-plan document cannot access neighboring files.
Use the same package's emitted declarations in a clean TypeScript consumer.

### 6.7 Who inlines what

`code/scripts/inlined_by.py <name> <tree digest>` reads the judge's recorded `gate.json` for every
release. It lists every release that inlines the named package with that tree digest. Keying on the
digest, not the commit, means an unchanged *M* is still matched at later commits.

When a fix to *M* must reach consumers, this is the list of packages to re-release, each through its
own gate.

### 6.8 After publish: the registry says what the tarball says

npm stores version metadata (dependencies, scripts, `bin`) separately from the tarball, and does not
check it against the tarball's `package.json`. A compromised publish step, or the owner's manual first
publish (VER31 §9.3), could therefore declare a dependency or an install script that the judged
tarball does not have. Consumers' npm resolves from the registry document.

So after publishing, the publish job fetches `https://registry.npmjs.org/<name>/<version>`. It
requires the following to equal the judged tarball's `package.json`, including their absence:
- the dependency keys;
- `scripts`;
- `bin`, `os`, `cpu`, `gypfile`.

It also requires `dist.integrity` to equal the npm SRI value independently
computed over the judged bytes. Fetch the registry tarball and compare its
length and SHA-256 with the judged artifact. This detects mismatches after
publication. A mismatch fails the job, and the owner deprecates or
unpublishes the version, as VER31 does for crates.io.

## 7. Each inlined package meets the floor itself

For every closure member, the gate runs these checks at the verified commit against the member's
directory at that commit:
- F1–F3;
- F5;
- F8 (§4.2);
- F9;
- F13.

They are run as if the member were being released, and no other check's result is required or
accepted.

A member's validation evidence (for REPO01's packages, its Phase 1b record; otherwise, the F5 suites
VER31d §4.2 requires) MUST:
- parse against a named schema;
- bind, by SHA-256, every git-tracked file in the member's directory at the verified commit, as F4's
  freshness rule does.

A missing, unparsable or stale record is a refusal.

Inlining a package that could not be released on its own is a refusal. The report lists each member,
each check, and the evidence digest.

## 8. F4: the review covers what ships

F4 already requires the security review to cover every file in the built artifact, so the inlined
files are in scope. *P*'s required set now also includes each closure member's own F4 required set at
the verified commit:
- its tracked source;
- its lockfile, which pins the compiler that produced the inlined bytes;
- its BUILD file;
- its build configuration on its ancestor path.

The falsification suite gains two cases. Each must be refused:
- an inlined file missing from `security-review.json`;
- a member's lockfile missing from it.

## 9. VER31a §2.4: the disclosure

The disclosure already names the first-party closure and each member's tier. It now also states,
for each member:
- that it is inlined;
- the commit it was built from;
- its tree digest;
- the SHA-256 of its canonical `inlined.json` entry (§6.3).

The judge generates the disclosure block from its own record. The block in the release notes MUST be
byte-equal to it.

## 10. What a consumer gets

A published package fetches nothing else from the registry and runs no install script. A later
malicious release of an inlined dependency does not reach its consumers. A fix to an inlined
dependency reaches them only through a new release of each package that inlines it (§6.7), and each
of those passes its own gate.

The same code may ship more than once, and that cost is accepted.

## 11. What this does not do

- **Other lanes.** Cargo, Go, Python and the rest keep the §4.2 tree rule. Their pack steps (vendoring
  a path crate, for example) are separate amendments. Until a lane has one, a first-party runtime
  dependency in that lane is still a refusal at release time.
- **Same-realm tampering** (§1, §5.5).
- **Licences.** Every package this spec names declares `"license": "MIT"` and is covered by the
  repository's root `LICENSE`. The pack step refuses a member whose `license` differs from *P*'s
  until a rule for shipping another notice exists.

## 12. Order of work

Each step is its own pull request, with tests and at least one negative control.

1. This spec, with the VER31a §2.3 schema change, for owner review.
2. The `path` field and the §4.1 map checks; F8 on the tree (§4.2), in `release_gate.py`.
3. `inline_pack.py`: the closure, the copy, the manifest generator, the rewrite and `inlined.json`.
   These are pure functions over an injected file view, with property tests. Examples of the
   properties:
   - rewriting is idempotent;
   - every rewritten specifier resolves inside the artifact;
   - the generated `package.json` holds only allowlisted keys.
4. The pinned parser and F8e and F8f, each with the §6.5 negative controls.
5. The `rebuild` and `observe` jobs, F8c, F8d and F8g, run as a dry run against a packed
   `paint-vm-svg`.
6. Packaging the paint chain (§5.1), then the cross-copy tests (§5.5).
   Apply the checks to the directed-graph package-role pilot before proceeding
   to state-machine, CLI Builder and doc-shard. Prove the installed command
   path before tagging doc-shard.
7. `inlined_by.py`, the disclosure generator, and the post-publish registry check (§6.7, §9, §6.8).

Nothing is published by any of these steps. First publication stays with the owner (VER31 §9.3).

## 13. Open questions for the owner

- **Q1.** May *P* inline a member at a different commit, for example a contracts package pinned at
  its last release? This draft says no. One verified commit for everything that ships is what makes
  F8c a single rebuild.
- **Q2.** Should `inlined/` keep each member's `README.md` and `CHANGELOG.d/`, so a reader of the
  artifact can see what each copy is? This draft ships what each member's `files` list selects,
  which today is runtime files only.
- **Q3.** The `rebuild` and `observe` jobs add two runners to every npm release. Accept that cost,
  or fold `observe` into `rebuild`? This draft keeps them separate: `observe` runs the artifact's
  code, and `rebuild` must stay clean.

## 14. Change record

- r1, 2026-12-26: first draft.
- r2, 2026-12-26: revised after its first security review, which did not pass (6 HIGH, 8 MEDIUM).
  - **F8e is now an allowlist.** Every specifier must resolve inside the artifact, checked with a real
    parser. Dynamic resolution is refused. Unreviewed file types are refused (H1, H2).
  - **New checks:**
    - F8f, a raw-bytes scan for the scope token;
    - F8g, an observed install against canaries;
    - a post-publish check that the registry document matches the tarball (M7).
  - **The shipped manifest** is generated from a key allowlist. There is one `package.json`, no
    `node_modules`, and no `.gyp` (H3).
  - **F8c** covers the whole artifact and runs in a new, separate `rebuild` job. Its reproducibility
    conditions are stated (H4, H5, M8).
  - **Members must also pass** F8, F9 and F13, and F4 covers their lockfiles. "Meets the floor" and
    "evidence" are defined, with freshness binding (H6, M1).
  - **The name map** uses VER31a's one schema plus `path`, is checked against `main` and every
    earlier tag, is one-to-one, and refuses look-alike names (M2).
  - **The tree rule** is an exact `file:` allowlist; F8b no longer compares dependencies to the tree
    (M3).
  - **Closure rules** for peer, optional and dev dependencies (M4).
  - **Cross-copy shared state** is forbidden and checked, including `Symbol.for` and `globalThis`,
    with a hostile co-installed copy in the test (M5).
  - **`inlined.json`** is canonical and byte-compared, never trusted downstream (M6).
  - **Smaller fixes:**
    - the rewrite uses the parser (L1);
    - no source maps ship (L2);
    - case and normalization collisions are refused (L3);
    - the layout mirrors the package root, and sub-paths resolve through `exports` (L4);
    - jobs check out the verified commit, and `inlined_by.py` keys on tree digests (L5);
    - the threat model is stated in §1.
- r3, 2026-12-30: reconciles the inlining graph with VER31d/e and VER37,
  binds the observed-install receipt to the judged tarball, and requires the
  doc-shard command, manifest entries and refusal cases to survive packing.
- r4, 2026-12-30: adds checked lock and build-time source resolution, protected
  observation and pinned loader checks. It binds command requirements to
  the release profile and assigns the released doc-shard binary to its VER37
  composer.

# Build Tool Site Inputs — package-owned site source declarations

**Status:** Draft for fresh review. **Nothing in this document is active.**

> **Superseded in scope by
> [`build-tool-package-inputs.md`](build-tool-package-inputs.md).** That
> document replaces this draft's closed two-site table (§3.3) with a general
> per-package, append-only input log (KILN07 change shards) covering every package,
> including `code/sites/products`. Its §4.3 keeps this draft's strict JSON
> admission (§4 here), and its §7.1 keeps the race-safe read and
> change-source rules (§9 and §11.1 here), by reference. Read the rest of
> this document as background only.

> **Reconstruction notice.** This specification is a *reconstruction*. An
> earlier draft of this contract was written, independently reviewed and
> accepted on another machine, and was lost before it was ever pushed (lost
> contract SHA-256
> `e47d34d2b6441d7e003018a47a3ff3d50c811c40a64155273cea4a7b3f4dafd1`). That
> text cannot be recovered or compared with this one. Everything below was
> re-derived from the issue trail (#20842, #20786, #20882, #20851, #20921,
> #20886, #20889, tracker #20784) and from the code on `main`. The earlier
> acceptance therefore does **not** carry over: this document needs its own
> design and security review, and every constant, error code and byte layout
> in it should be read as a proposal until that review accepts it.

**Builds on:** [`build-tool-conformance.md`](build-tool-conformance.md)
(source-input registry, site roots), [`build-plan-v1.md`](build-plan-v1.md).
**Companion:** [`build-plan-v2.md`](build-plan-v2.md) (plan schema 2 and the
`site_input_policy` value).

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Overview

The repository has two small web sites that the build tool builds like any
other package: the blog (`code/sites/blog`) and the landing page
(`code/sites/landing-page`). Each is a TypeScript program whose *content* is
not TypeScript: Markdown posts, a landing document, images, and small JSON
"identity sidecar" files that give every piece of content a stable id.

Today the build tool only knows about that content because every single file
is listed, by name, in one shared registry
(`code/specs/fixtures/build-tool-v1/language-source-input-registry.json`, rows
`typescript-blog-authored-inputs` and `typescript-landing-page-authored-inputs`).
Publishing a blog post therefore means editing shared build-tool policy,
regenerating its projections in every build-tool port, and re-pinning digests.
A blog post should not be a build-tool change.

This contract replaces the per-file list with a **package-owned declaration**:
a small, closed, versioned JSON object inside each site's own `package.json`
that says "my authored content is the whole `data/` directory (and, for the
landing page, `landing.css`)". After a later, separate activation step, a new
post is just two new files under `data/`; no central file changes.

An analogy: the old model is a guest list at the door with every guest's name
on it. The new model is a rule — "everyone in this one fenced room is a
guest" — plus a careful guard who checks the fence has no holes. Most of this
document is about the fence: what may be inside the room, how it is read
without being tricked, and how a stale saved plan is prevented from waving
someone through.

### 1.1 What this contract defines

- The **carrier** and exact shape of the declaration (§3).
- **Strict JSON admission** for the three kinds of JSON bytes involved (§4).
- The declaration's **normalized frame and digest**, with literal vectors (§5).
- The **input set** each site hashes, and what is preserved unchanged (§6).
- **Authored-tree admission**: names, types, bounds (§7).
- **Identity sidecars**: shape, pairing, orphan and missing behaviour (§8).
- **Race-safe reads** and the platform matrix (§9).
- The **site hash** (§10) and **selection / invalidation** rules (§11).
- **Failure outcomes** and the error-code table (§12).
- **Activation** as an explicit non-goal of this document (§13).
- The **PR decomposition** with acceptance witnesses (§15).

### 1.2 What this contract does not do

- It does not rename graph keys, migrate graph identity, or rewrite the shell
  BUILD files as Starlark.
- It does not add an SDK, a scheduler, a cache framework, a generic filesystem
  layer, or executable configuration.
- It does not remove registry policy fingerprints (#20787).
- It does not cover `code/sites/products` (#20889, §16).
- It does not activate anything. No registry row, digest, projection, site
  file or `package.json` changes with this document.

## 2. Where things stand on `main`

These facts were read from the code at the reconstruction base and are what
the contract must stay compatible with.

| Fact | Blog | Landing page |
|---|---|---|
| Canonical package root | `code/sites/blog` | `code/sites/landing-page` |
| Graph key (stays stable) | `unknown/blog` | `unknown/landing-page` |
| Source profile | TypeScript | TypeScript |
| BUILD fronts | `BUILD`, `BUILD_windows` (shell) | `BUILD`, `BUILD_windows` (shell) |
| Authored tree | `data/` (23 payloads, 23 sidecars) | `data/` (2 payloads, 2 sidecars) |
| Extra authored file | none | `landing.css` |
| External input | none | `code/sites/data/portfolio-stats.json` |

- Discovery buckets both sites as language `unknown`, because they are not
  under `code/packages/<lang>` or `code/programs/<lang>`. The hasher's
  `sourceInputProfile` then maps an `unknown` package to the TypeScript
  profile **only** when its path is an exact three-component
  `code/sites/<name>` root below the repository root the hasher locates
  **and** that root is named by a TypeScript `package_exact_inputs` rule. Any
  other `unknown` package fails before traversal. (Today the hasher locates
  that repository root by walking up to the *nearest* real `.git`. That is a
  description of the legacy hasher, not a rule this contract keeps: §3.4
  defines the repository root for an active site as the single top-level root
  of the invocation, not the nearest `.git`.)
- Both sites use shell BUILD files, so `DeclaredSrcs` is empty and the Go
  tool selects them by package-path prefix. `DeclaredSrcs` is populated only
  from evaluated Starlark targets; setting it for a site would switch the
  hasher into declared mode and can drop ordinary TypeScript selectors. This
  contract therefore does **not** use `DeclaredSrcs`.
- `package.json` is already a TypeScript `root_exact_basenames` input, so its
  bytes are already part of each site's hash. That is why it is a safe
  carrier: a declaration edit is already a source edit.
- The landing page's render stage reads
  `../data/portfolio-stats.json`, outside its package root. That file is
  registered as an external repository input for `unknown/landing-page`
  (`landingPortfolioStatsPaths` in the Go tool's `repository_inputs.go`), so a
  statistics refresh selects and re-hashes the landing page.
- The ordinary source walk prunes directories whose name is in the shared
  `generated_directory_components` list (`node_modules`, `dist`, `build`,
  `vendor`, `.git`, and so on) and skips symlinks, reparse points and
  non-regular files.

## 3. Carrier and declaration

### 3.1 Carrier

The declaration lives in the site's existing `package.json`, at the property
path `codingAdventures.siteInputs`:

```json
{
  "name": "@coding-adventures/blog-site",
  "codingAdventures": {
    "siteInputs": {
      "version": 1,
      "graphKey": "unknown/blog",
      "packageRoot": "code/sites/blog",
      "sourceProfile": "typescript",
      "authoredTrees": ["data"],
      "authoredFiles": []
    }
  }
}
```

```json
{
  "name": "@coding-adventures/landing-page-site",
  "codingAdventures": {
    "siteInputs": {
      "version": 1,
      "graphKey": "unknown/landing-page",
      "packageRoot": "code/sites/landing-page",
      "sourceProfile": "typescript",
      "authoredTrees": ["data"],
      "authoredFiles": ["landing.css"]
    }
  }
}
```

(Both examples are abbreviated carriers: a real `package.json` keeps all its
other members.)

Why `package.json` and not a new file: it already exists, it is already
hashed and selected for both sites, npm ignores unknown top-level members,
and it needs no Starlark rewrite. A new file would need its own registration,
which is the problem being removed.

The carrier is read as bytes and parsed by the strict parser of §4. It is
never evaluated, and no npm loader is involved.

### 3.2 The declaration object

`siteInputs` is a **closed** object. In version 1 it has exactly these six
members, each exactly once, in any order:

| Member | JSON type | Meaning |
|---|---|---|
| `version` | integer token (§4.5) | Declaration version. Only `1` is supported. |
| `graphKey` | string | The existing build-graph key this declaration binds. |
| `packageRoot` | string | Canonical repository-relative package root. |
| `sourceProfile` | string | Source-input profile used for ordinary inputs. |
| `authoredTrees` | array of strings | Package-relative directories admitted whole. |
| `authoredFiles` | array of strings | Package-relative exact files admitted. |

Any other member, a missing member, or a member of the wrong JSON type is
rejected. Both arrays MUST be strictly ascending by the bytes of their decoded
UTF-8 strings (which also forbids duplicates). An empty array is valid and is
preserved as empty; it is not the same as a missing member.

### 3.3 The closed binding table

Version 1 recognises **exactly two** declarations. After JSON decoding, the
six values MUST equal one row of this table byte for byte:

| `graphKey` | `packageRoot` | `sourceProfile` | `authoredTrees` | `authoredFiles` |
|---|---|---|---|---|
| `unknown/blog` | `code/sites/blog` | `typescript` | `["data"]` | `[]` |
| `unknown/landing-page` | `code/sites/landing-page` | `typescript` | `["data"]` | `["landing.css"]` |

The table is part of this specification, not something a package can extend.
A declaration is not a general mechanism for a package to name arbitrary
inputs; it is a package-owned *statement* that the build tool checks against
a reviewed, closed set. Adding a third site, another tree, or another file is
a new declaration version or a reviewed table change, with new vectors.

### 3.4 Root binding: a copied declaration cannot impersonate another root

A declaration has authority only when **all** of the following hold:

1. The carrier was read from `<root>/package.json`, where `<root>` is the
   *canonical root* of the package: the repository-relative path of the
   directory that holds the carrier, computed by the build tool from its own
   no-link traversal from the repository root (§9). The canonical root never
   comes from the declaration, from a saved plan, or from a path-suffix match.
   The **repository root** is the single top-level root established for the
   invocation: the `-root` argument if one is given, otherwise `git rev-parse
   --show-toplevel` run from the current directory. Active sites are
   **refused** (`SITE_INPUT_DECLARATION_FOREIGN_ROOT`) if `git rev-parse
   --show-superproject-working-tree` is non-empty (the root is a submodule),
   or if `git -C <root>/.. rev-parse --show-toplevel` succeeds (the root is
   nested inside another worktree). It is fixed once per run. The
   canonical-root computation never uses a nearer `.git` found *below* the
   established repository root; such an entry is refused (below), not adopted.
2. `<root>` is one of the two `packageRoot` values in §3.3.
3. The declaration's `packageRoot` equals `<root>`.
4. The declaration's remaining five values equal the table row for `<root>`.
5. The graph key the build tool computed for the package at `<root>` equals
   the declaration's `graphKey`.

So pasting the blog's declaration into the landing page's `package.json`
fails rule 3; pasting it into `code/packages/typescript/anything/package.json`
never satisfies rule 2. The declared `packageRoot` is a *claim to be checked*,
never a path to be followed, so a value such as `../../etc` or
`code/sites/blog/../landing-page` is simply a table mismatch: no path derived
from declaration text is ever opened.

**No nested repository roots.** A submodule or a stray nested repository
would otherwise let a `.git` entry relocate what "the repository root" means
and so what a canonical root is. A `.git` entry of **any** type (directory,
file or gitlink, symbolic link, anything else) on any path component between
the repository root and the package root, on every component of an external
input's path (for the landing page: `code`, `sites`, `data`), or inside the
package root, refuses the package with `SITE_INPUT_DECLARATION_FOREIGN_ROOT`.
"Inside the package root" means the bounded whole-site walk of §6.1; generated
directories pruned by name there are not examined. The check uses the same pinned, no-link
traversal as §9, so it names an entry rather than following it. The package
root's own ancestors up to the repository root are examined; the repository
root's own `.git` is the expected one and is not an error.

Where a declaration appears outside the two canonical roots:

- At any other exact `code/sites/<name>` root (today: `code/sites/products`),
  the package is refused with `SITE_INPUT_DECLARATION_FOREIGN_ROOT`. Site
  roots are already individually admitted by the hasher, and a site that
  carries a declaration this version does not recognise must not be hashed as
  if the declaration meant something.
- In an ordinary package (`code/packages/**`, `code/programs/**`), a
  `codingAdventures.siteInputs` member has **no effect**. Its bytes are hashed
  as part of that package's `package.json` like any other text, and it admits
  no `data/` tree, no stylesheet and no sidecar. The neutral corpus MUST keep
  proving this (the existing case
  `source-collection-typescript-site-foreign-package.json` is the model:
  same-shaped files in an ordinary TypeScript package stay excluded).

### 3.5 Inactive and active modes

Until activation (§13) the declaration is **inactive**:

- Absence of the declaration at a site root is ordinary, valid data. A parser
  reports "absent"; nothing fails.
- A present declaration is parsed and validated only by code that has no live
  caller. It grants nothing.

After activation, a root is **active** when the build tool's own compiled
registry projection says it is declaration-governed. Activity is a property of
the tool's reviewed policy, **never** of whether a declaration happens to be
present. That direction matters: if presence switched the mode, deleting the
declaration would quietly switch a site back to "no authored inputs". For an
active root, absence is `SITE_INPUT_DECLARATION_MISSING` and the package is
refused.

Both active roots are validated **globally**: on every run, before shard
filtering and independently of which packages a saved plan lists, the tool
reads and validates the declaration at both canonical roots. A shard that
contains neither site is still valid (an empty or site-free shard is not an
error), but it does not skip the global check.

## 4. Strict JSON admission

Three kinds of JSON bytes are admitted under this contract:

| Document | What it is | Raw-byte bound (inclusive) |
|---|---|---|
| Carrier | a site's whole `package.json` | 1,048,576 bytes |
| Declaration | the `siteInputs` value, from its `{` to its matching `}` as the bytes appear in the carrier | 4,096 bytes |
| Sidecar | one `.<name>.id.json` identity file (§8) | 4,096 bytes |

Ordinary JSON libraries are too forgiving for a security boundary: most
accept duplicate keys (and disagree about which one wins), many accept lone
surrogates, and some accept numbers like `1.0` where an integer is meant. Two
parsers that disagree about one document are a way to show the reviewer one
thing and the build another. The rules below make every admitted document
mean exactly one thing.

### 4.1 Size first

The bound applies to **raw bytes**, before any decoding. A reader requests at
most *bound + 1* bytes; receiving the extra byte is
`SITE_INPUT_BYTES_TOO_LARGE`. For the declaration, the measured span is the
exact brace-to-brace byte range inside the carrier, internal whitespace and
escape sequences included, surrounding bytes excluded. A zero-length document
is invalid JSON, not "absent".

### 4.2 Encoding

The bytes MUST be well-formed UTF-8: no overlong forms, no encoded surrogates
(U+D800–U+DFFF), nothing above U+10FFFF, no truncated sequence. A leading
byte-order mark is rejected. Violations are `SITE_INPUT_JSON_INVALID`.

### 4.3 Grammar and depth

The document MUST be exactly one RFC 8259 JSON value, and that value MUST be
an object. Only JSON whitespace (space, tab, line feed, carriage return) may
precede or follow it. Comments, trailing commas, single quotes, unquoted
names, `NaN`/`Infinity`, and any trailing non-whitespace byte are rejected
(`SITE_INPUT_JSON_INVALID`).

The **nesting depth limit is 64**. The top-level object is depth 1; each
object or array opened inside another adds 1. Opening a container at depth 65
is `SITE_INPUT_JSON_DEPTH`. The check happens as the container opens, so a
hostile document cannot force deep recursion before being refused. The
declaration and sidecar are measured from their own top-level object; the
declaration's position inside the carrier also counts toward the carrier's
own limit.

### 4.4 Strings, escapes and duplicate keys

Inside a string:

- An unescaped control character (U+0000–U+001F) is rejected.
- The only escapes are `\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t` and
  `\uXXXX` with exactly four hexadecimal digits (either case).
- Every decoded string MUST be a sequence of **Unicode scalar values**. A
  `\uD800`–`\uDBFF` escape (high surrogate) MUST be followed immediately by a
  `\uDC00`–`\uDFFF` escape (low surrogate); the pair decodes to one scalar
  value. A lone high surrogate, a lone low surrogate, or a pair in the wrong
  order is rejected.
- `\u0000` is rejected: no decoded string may contain U+0000.

**Duplicate keys are compared after decoding.** Within every object in the
document, at every depth, two members whose names decode to the same sequence
of scalar values are duplicates and the document is rejected with
`SITE_INPUT_JSON_DUPLICATE_KEY`. Comparison is exact: no Unicode
normalization and no case folding. So `"version"` and `"version"` are the
same key and are rejected together, while `"version"` and `"Version"` are
different keys (and `Version` is then an unknown member where the object is
closed).

**Cost bounds.** Duplicate-key detection (here) and the case-fold collision
check (§7.2) MUST run in O(n log n) time or better in the number of members or
names: a hash set over the decoded names, or a sort followed by a comparison of
adjacent elements. Comparing every pair is O(n²) and is not permitted. To keep
even a correct implementation bounded, **one JSON object MUST NOT have more
than 65,536 members**; the 65,537th member is `SITE_INPUT_JSON_INVALID`. The
cap is checked as members are read, so a hostile carrier cannot force a large
allocation before being refused.

The duplicate rule applies to the **whole** carrier, including members this
contract otherwise ignores (`scripts`, `dependencies`, and so on). A duplicate
`codingAdventures` or `siteInputs` member is therefore always an error, never
"first wins" or "last wins".

### 4.5 Integer tokens

Where this contract calls for an integer (`version` here; the version members
of `site_input_policy` in `build-plan-v2.md`), the value MUST be a JSON number
**token** that:

- consists only of ASCII digits `0`–`9`;
- is 1 to 9 digits long; and
- has no leading zero unless the token is exactly `0`.

A sign (`-1`, `+1`), a fraction (`1.0`), an exponent (`1e0`, `1E0`), a leading
zero (`01`), a tenth digit, or a string (`"1"`) is a malformed integer:
`SITE_INPUT_DECLARATION_MALFORMED`. A *well-formed* integer token whose value
is not supported (for `version`: anything other than `1`, including `0`) is a
different outcome: `SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED`. The split
lets a reader tell "garbage" from "newer than me".

Numbers elsewhere in the carrier (outside the closed objects) need only be
syntactically valid RFC 8259 numbers; they are not interpreted.

### 4.6 Unknown members and unsupported versions

- **Declaration:** closed. Any member other than the six in §3.2 is
  `SITE_INPUT_DECLARATION_UNKNOWN_MEMBER`. Version is checked before unknown
  members are reported, so a future-version declaration with new members
  reports `SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED`.
- **Sidecar:** closed over the member set in §8.2; anything else is
  `SITE_INPUT_SIDECAR_INVALID`.
- **Carrier:** open at its top level and inside `codingAdventures`. Other
  `package.json` members, and siblings of `siteInputs`, are tolerated and
  uninterpreted (their bytes are still hashed, and they still obey §4.1–§4.4).
  `codingAdventures`, when present, MUST be an object, and `siteInputs`, when
  present, MUST be an object; otherwise `SITE_INPUT_DECLARATION_MALFORMED`.

A carrier with no `codingAdventures` member, or whose `codingAdventures` has
no `siteInputs` member, yields **absent** (§3.5).

### 4.7 Failure discipline

Every parser returns either a complete, immutable result or an error with the
zero result. It never returns partial data, retains no view of its input, and
never falls back to a lenient parse. Parsing grants no authority by itself:
a parsed declaration is not a validated one, and a validated one is not
activation.

## 5. Declaration digest

### 5.1 The normalized frame

Two declarations that mean the same thing can differ in bytes: member order,
whitespace, `\u` escapes. The **normalized frame** removes those differences
by re-encoding the six *decoded* values in a fixed order with explicit
lengths, so that one meaning has exactly one byte string.

Notation:

- `U64(n)` is `n` as 8 bytes, unsigned, big-endian.
- `STR(s)` is `U64(len)` followed by the UTF-8 bytes of the decoded string
  `s`, where `len` is the byte length.
- `LIST(xs)` is `U64(count)` followed by `STR(x)` for each element in order.
- `MAGIC` is the 44 ASCII bytes
  `coding-adventures/site-inputs/declaration/v1` followed by one zero byte
  (45 bytes total). It is the domain separator: no other hash in the build
  tool starts with these bytes, so a declaration digest can never be confused
  with a file hash or a package hash.

```
frame = MAGIC
     || U64(version)
     || STR(graphKey)
     || STR(packageRoot)
     || STR(sourceProfile)
     || LIST(authoredTrees)
     || LIST(authoredFiles)
```

The frame is defined only for a declaration that has passed §3 and §4. The
**declaration digest** is the SHA-256 of the frame, written as 64 lowercase
hexadecimal characters.

### 5.2 Literal vectors

These are the two complete frames, as hexadecimal, 32 bytes per line. They
were produced by the script in Appendix A, not typed by hand; an
implementation MUST reproduce both exactly.

**Blog** — 142 bytes:

```
636f64696e672d616476656e74757265732f736974652d696e707574732f6465
636c61726174696f6e2f7631000000000000000001000000000000000c756e6b
6e6f776e2f626c6f67000000000000000f636f64652f73697465732f626c6f67
000000000000000a747970657363726970740000000000000001000000000000
0004646174610000000000000000
```

SHA-256: `1ba37d624895b94161d8280cc80982d5ceec9c8c0267404ab7915d8ef799b0b9`

**Landing page** — 177 bytes:

```
636f64696e672d616476656e74757265732f736974652d696e707574732f6465
636c61726174696f6e2f76310000000000000000010000000000000014756e6b
6e6f776e2f6c616e64696e672d706167650000000000000017636f64652f7369
7465732f6c616e64696e672d70616765000000000000000a7479706573637269
7074000000000000000100000000000000046461746100000000000000010000
00000000000b6c616e64696e672e637373
```

SHA-256: `927162b76b3837761e4a653697b4b72b1a9582b48d49582825add25206749b4b`

Reading the blog frame by hand: 45 bytes of `MAGIC`; `0000000000000001`
(version 1); `000000000000000c` then the 12 bytes of `unknown/blog`;
`000000000000000f` then the 15 bytes of `code/sites/blog`;
`000000000000000a` then `typescript`; `0000000000000001` (one tree),
`0000000000000004`, `data`; and `0000000000000000` (zero files).
45 + 8 + 20 + 23 + 18 + 20 + 8 = 142.

Because only two declarations are valid in version 1, these two digests are
the only two declaration digests a version-1 implementation can ever produce.

### 5.3 What the digest is not

**A declaration digest is not source-freshness evidence and not
plan-freshness evidence.** It says "the declaration I read had this meaning".
It says nothing about the bytes under `data/`, about which packages are
affected by a change, or about whether a saved plan still matches the
checkout. Two checkouts with completely different blog posts have the same
blog declaration digest. Any rule that needs freshness uses the site hash
(§10) and the change-range rules (§11), never the digest alone.

## 6. The input set

### 6.1 What a site hashes

For an active site, the **local input set** is the union of:

1. **Ordinary inputs** — exactly what the TypeScript profile selects for the
   package root today, *minus* the per-content `package_exact_inputs` rows
   that activation removes: the universal BUILD filenames, the root exact
   basenames (`package.json`, `package-lock.json`, `tsconfig.json`, …,
   `required_capabilities.json`), the recursive TypeScript/JavaScript
   suffixes, and the scoped inputs, with generated directories pruned as
   today.
2. **Authored inputs** — every regular file in each declared authored tree,
   admitted under §7 and §8, plus each declared authored file.

The union is **de-duplicated by package-relative path**. Overlap is real: the
blog's `data/assets/pipeline-steps.js` is both an ordinary input (suffix
`.js`) and an authored-tree file. It is hashed once, and it is **captured
once**, by the authored collector (§7, §9); the ordinary selection never opens
it a second time.

**One capture, no legacy reader.** For an active site, every byte that enters
the §10 stream comes from a single capture made under the §9 protocol and
revalidated under §7.4. The site hash is computed **entirely by the new
collector**, which applies the ordinary TypeScript-profile selection rules
(item 1) itself, over pinned reads. Concretely:

- The ordinary local inputs (`BUILD`, `package.json`, `*.ts`, and the rest of
  item 1) are selected and read by the collector, not by the legacy
  `Lstat`-then-open-by-name reader. That reader is a check followed by a
  separate open (§9.1) and is not used for any byte of an active site.
- The `package.json` bytes in the stream are **the very buffer** the
  declaration was parsed from. The carrier is read once, not once for the
  declaration and again for its hashed bytes, so the declaration the tool
  validated and the bytes it hashed cannot differ.
- A path that is both ordinary and authored is captured once, by the authored
  collector, and appears once in the stream.
- The **external** input (`code/sites/data/portfolio-stats.json` for the
  landing page) is reached by pinned, no-link component traversal **from the
  repository-root handle** (`code`, `sites`, `data`, then the file, each pinned
  from its held parent under §9.2), and is snapshotted and revalidated exactly
  like the carrier. It is not read by name.
- **Links and special files are rejected, not skipped.** The legacy walker
  *skips* symlinks, reparse points and special files. A collector that copied
  that would let a committed `src -> ../../elsewhere` feed bytes to the build
  that are neither hashed nor selected. So, in an active site's ordinary area:
  generated-directory names (§2) are pruned **by name before any pin** (so a
  symlinked `node_modules` is fine, as today); every other entry is pinned with
  `O_PATH` (§9.2); a link, reparse point or special file is
  `SITE_INPUT_ENTRY_TYPE` (rejected, not skipped); and regular files the
  profile does not select are never read-opened.
- **The ordinary selection MUST NOT descend into a declared authored tree.**
  Matches inside `data/` come from the bounded collector's immutable facts
  (§7.4), never from a second, unbounded directory walk. The whole-site
  traversal, ordinary and authored together, is charged against the §7.3
  budgets, so the legacy walker's lack of bounds (and its failure to prune
  `data/`) cannot be used to bypass them.

The whole `data/` tree is admitted on purpose, including files no page
currently references. **Conservative invalidation from an unreferenced data
file is intentional.** The alternative — hashing only referenced assets —
needs either another per-file list (the thing being removed) or a build-tool
copy of Forme's reference resolution, and it has a hole: the moment a post
starts referencing an asset that was not yet listed, the build reads a file
the hash does not cover. Hashing the bounded whole tree closes that
newly-referenced-asset hole. The cost is that an unused file under `data/`
rebuilds its site, which is cheap and safe.

Each **authored file** (`landing.css`) MUST exist as a regular file directly
at the declared package-relative path and is read under the same rules as a
tree file (§9). It is an exact path, not a pattern: `Landing.css`,
`landing.css.bak` and `styles/landing.css` are not it.

### 6.2 What is preserved, unchanged

Activation of this contract MUST NOT change any of the following, and the
acceptance witnesses in §15 check each one:

- **Graph keys.** `unknown/blog` and `unknown/landing-page` stay exactly as
  they are. "Explicit identity" in #20786 means a *validated binding* between
  the existing key, the canonical root and the TypeScript profile — not a
  rename.
- **The external portfolio-stats boundary.** `code/sites/data/portfolio-stats.json`
  remains a registered external repository input of `unknown/landing-page`
  only. It is outside the package root, is not part of any authored tree, and
  is not mentioned in the declaration. It keeps selecting and re-hashing the
  landing page (and only the landing page) exactly as today. Sibling files in
  `code/sites/data/` gain no relation to either site.
- **Both shell BUILD fronts.** `BUILD` and `BUILD_windows` for each site keep
  their exact command lines, their `# build-tool: deps=` dependency lists and
  their toolchain needs. The declaration adds no command, dependency or
  toolchain, and the platform-selected BUILD rule is unchanged.
- **Product assertions.** Every existing site build, test, benchmark and
  output assertion remains required.
- **Generated boundary.** Generated-directory pruning for ordinary inputs is
  unchanged. `dist/`, `.forme/`, `node_modules/` and the rest are never
  inputs.
- **VCS boundary.** `.git` and other VCS directories are never traversed.
- **Link boundary.** No symlink, junction, reparse point or other link is
  ever followed, inside or outside an authored tree.

## 7. Authored-tree admission

The ordinary source walk *skips* what it does not like. Inside an authored
tree that is not good enough: Forme reads `data/` with its own walker, so a
file the hasher silently skipped could still be read by the build. The
authored tree is therefore admitted **whole or not at all**: anything that is
not clearly admissible fails the package instead of being left out of the
hash.

### 7.1 Entry types

Inside an authored tree, every entry MUST be either a directory or a regular
file. A symbolic link, junction or other reparse point, FIFO, socket,
character or block device, or any other type is rejected with
`SITE_INPUT_ENTRY_TYPE` — rejected, not skipped. Every entry MUST be on the
same filesystem device as the package root; a mount point inside the tree is
rejected the same way. Because a *bind mount* of the same filesystem keeps its
device number, the device check alone cannot see it. So every pinned handle's
**mount id** MUST equal the mount id of the **repository root** (not of the
package root, which a bind mount could itself replace). "Every pinned handle"
means the ancestors between the repository root and the package root, the
package root, every ordinary and authored entry, the carrier, and each
component and the file of an external input chain (so a bind mount at the
package root or at `code/sites/data` is refused). A mismatch is
`SITE_INPUT_ENTRY_TYPE`. The mount id is obtained with `statx`
`STATX_MNT_ID_UNIQUE` when the kernel offers it, else `STATX_MNT_ID`; **one
kind of id is used for the whole run**, and every `statx` result's `stx_mask`
MUST contain the requested mount-id bit. A kernel that cannot report the
requested id is `SITE_INPUT_UNSUPPORTED_HOST`; there is no weaker fallback.
**Every captured regular file** (ordinary, authored, the carrier and the
external input) MUST have a link count of exactly one (`st_nlink == 1`), else
`SITE_INPUT_ENTRY_TYPE`: a Git checkout never creates hard links in the
working tree, so a second link means the inode is also reachable from
somewhere outside the tree and may be written through that other name. The authored tree root itself (`data`) MUST be a real
directory; if it is missing or of another type the outcome is
`SITE_INPUT_TREE_UNAVAILABLE`.

### 7.2 Portable names

Every name component inside an authored tree, and every authored file name,
MUST satisfy all of:

- **drawn from the portable ASCII set**: only the letters `A`–`Z` and `a`–`z`,
  the digits `0`–`9`, and the three characters `.`, `-` and `_`. Every other
  byte, and in particular every non-ASCII character, is rejected with
  `SITE_INPUT_NAME_INVALID`. This is deliberately narrower than "well-formed
  UTF-8": every authored name on `main` today is ASCII, and restricting the
  set removes whole classes of host disagreement at once (Unicode case-folding
  and normalization collisions, superscript-digit device names such as
  `COM¹`, bidirectional and invisible characters). The rules below still
  apply on top of it;
- 1 to 255 bytes;
- not `.` or `..`;
- does not end in a space or a full stop (a space cannot occur in the ASCII
  set, so in effect: does not end in `.`);
- is not a Windows device name: `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`,
  `CONOUT$`, `CLOCK$`, `COM1`–`COM9`, `LPT1`–`LPT9`, compared
  ASCII-case-insensitively, with or without an extension. (`CONIN$`, `CONOUT$`
  and `CLOCK$` contain `$`, which the ASCII set already excludes; they stay
  listed so the list remains complete if the set is ever widened, and the
  superscript-digit forms `COM¹`–`COM³` and `LPT¹`–`LPT³` are excluded by the
  ASCII restriction for the same reason);
- is not a **generated-directory name**: a name in the shared
  `generated_directory_components` list is rejected here, for files and
  directories alike. Outside the tree those directories are pruned; inside it,
  pruning would hide files Forme can still read;
- if it begins with `.`, it is a well-formed sidecar name (§8.1). Any other
  hidden entry (`.DS_Store`, `.gitkeep`, a dot-directory) is rejected.

Within one directory, no two names may be equal after ASCII case folding
(`Post.md` beside `post.md` is rejected): such a tree cannot be checked out
faithfully on case-insensitive hosts. Because names are ASCII, ASCII folding
is the whole of case folding; there is no Unicode folding or normalization to
get wrong. The check obeys the cost bound of §4.4 (hash set, or sort and
compare adjacent names).

**Widening the set is a new declaration version.** Admitting any other
character is a change to what a declaration means, so it requires a new
declaration version (and new vectors), to be reviewed when #20886 qualifies a
case-insensitive host. A selected-but-rejected name is still *selected*
(§11.1), so a change that adds, say, a non-ASCII file under `data/` selects
the site and the hash then fails closed.

The full package-relative path of every entry MUST be at most 1,024 bytes.
Violations are `SITE_INPUT_NAME_INVALID`.

Names are checked on their **raw bytes as returned by the directory read**.
The tool never normalizes, case-folds or repairs a name and then reads the
repaired spelling.

### 7.3 Bounds

All limits are per site and per run.

| Bound | Limit |
|---|---|
| Directory depth, measured from the package root (its direct children are depth 1, so `data` is depth 1) | 8 |
| Entries (files plus directories), whole site: ordinary area, authored trees and authored files together | 4,096 |
| Raw name bytes, summed over all those entries | 262,144 |
| One file's content | 8,388,608 bytes |
| **Aggregate** content bytes, every captured file of the site (ordinary, authored, carrier, external) | 67,108,864 bytes |
| Entries requested per directory read page | at most 256 |

The depth, entry, name-byte and aggregate budgets cover the **whole site traversal**:
for an active site the ordinary-profile selection and the authored collector
are one bounded walk (§6.1), and nothing a site hashes is read outside it.

For scale: today the blog tree is 46 files and about 195 KB; the landing tree
is 4 files and about 492 KB.

Exceeding any bound is `SITE_INPUT_LIMIT_EXCEEDED`. Three rules make the
bounds real rather than advisory:

- **Paged reads, charged by raw name length.** Directories are read in pages.
  Every entry a page returns is charged — one entry and its raw name length
  in bytes — against the entry and name-byte budgets **before** the name is
  validated, sorted or retained. A directory stuffed with a million entries,
  or with enormous names, runs out of budget instead of out of memory. The
  page size requested is never more than the remaining entry budget plus one,
  so the entry that crosses the limit is observed and refused, not silently
  cut off.
- **Aggregate budget with a sentinel.** Before reading a file, the reader
  computes `allowed = min(per-file limit, remaining aggregate budget)`. It
  then requests at most `allowed + 1` bytes. The extra byte is a **sentinel**:
  if it arrives, the file is larger than allowed (or grew), and the read fails
  without ever buffering more than one byte past the limit. The number of
  bytes read MUST equal the size recorded at type admission.
- **No retry with larger limits**, and no partial result.

### 7.4 First-admission snapshots

Files can change while they are being read. The collector therefore keeps a
record of what each entry *was* when it was first admitted:

- At **first type admission** of an entry — the first time its type is
  established through its pinned handle (§9) — the collector records a
  snapshot: device, **mount id**, inode, **link count**, file type, size,
  modification time and status-change time. For a directory the two timestamps are what reveal an
  entry being added, removed or renamed underneath it.
- The first snapshot is **preserved**. A later observation of the same name
  never overwrites it; a later observation that differs is a failure.
- **At the end**, after all bytes are captured, every recorded snapshot and
  every name binding is **revalidated**: each name is pinned again from its
  held parent directory and compared with its first snapshot, and the package
  root, carrier and authored-tree roots are compared with theirs.

Any mismatch is `SITE_INPUT_CHANGED_DURING_READ`. On success the collector
returns **immutable facts**: the sorted package-relative paths, sizes and the
captured bytes. Hashing uses those captured bytes; nothing is re-read from
the filesystem afterwards.

## 8. Identity sidecars

### 8.1 What the real producer does

The sidecars come from Forme, the site generator, and this section is written
against its actual code rather than against a description of it.

- `forme-source-fs` (the source stage, with `persistIdentities: true` in both
  site configurations) looks for `<dir>/.<basename>.id.json` next to each
  content file. If the sidecar is **missing**, it mints a fresh UUIDv7 and
  **creates the file** (exclusive create), containing
  `{"logicalId": "<uuid>"}` pretty-printed with two spaces and a trailing
  newline. If the sidecar exists but is malformed, it throws.
- `forme-resolve-asset-refs-fs` (asset resolution) reads the same kind of
  sidecar for assets. If the sidecar is missing **or malformed**, it mints an
  id **in memory, without persisting it**, and carries on with a warning.
- Forme documents the sidecar shape as
  `{ "logicalId": "<uuid-v7>", "createdAt": "<iso?>", "note": "<?>" }` with
  only `logicalId` required, and its readers ignore unknown members and — like
  any `JSON.parse` — accept duplicate keys, last one winning.
- Forme's walker skips dot-entries and symlinks; sidecars are opened directly
  by name.

So in development Forme is forgiving: a build can succeed while silently
inventing an identity that differs on the next run, or while writing a new
file into the source tree. Neither is acceptable for a build whose result may
be cached. **The rule below is deliberately stricter than development Forme.**
It is a build-tool admission rule; it does not change Forme, and `forme watch`
keeps working as before.

A **sidecar name** is a name of the form `.` + *payload name* + `.id.json`,
where the payload name is itself a valid non-hidden portable name (§7.2).

### 8.2 Sidecar bytes

A sidecar is admitted under §4 (4,096-byte bound, UTF-8, depth 64, decoded
duplicate keys, scalar escapes). Its top-level object:

- MUST contain **exactly one** member whose **decoded** name is `logicalId`.
  Zero is an error; two (in any spelling — `"logicalId"` and
  `"logicalId"` are the same name) is an error. The value MUST be a
  string matching the UUIDv7 shape Forme itself checks:
  `^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`.
- MAY contain `createdAt` and `note`, each at most once and each a string.
  They are Forme's documented optional members and are not interpreted.
- MUST NOT contain any other member.

A violation is `SITE_INPUT_SIDECAR_INVALID`. A valid sidecar id is neither
pairing evidence nor freshness evidence on its own; it is one admitted fact.

There is **no tree-wide uniqueness rule** for logical ids. Two payloads with
the same id are Forme's concern (it detects them during a build); adding a
new global constraint here would be a behaviour change this contract does not
need.

### 8.3 Pairing

Within each directory of an authored tree, after names are admitted:

- Every regular file whose name is not a sidecar name is a **payload**.
- Every payload MUST have its sidecar in the **same directory**:
  `.<payload name>.id.json`. Otherwise: `SITE_INPUT_SIDECAR_MISSING`.
- Every sidecar MUST have its payload in the same directory. A sidecar whose
  payload is absent is an **orphan**: `SITE_INPUT_SIDECAR_ORPHAN`.
- A payload and its sidecar are paired by name only, never by id, content or
  proximity in sort order. A directory is never a payload.

Both payload and sidecar bytes are hashed (§10), so editing an id invalidates
the site just like editing a post.

**Missing** is an error because the real producer would otherwise create the
file during the build (a source-tree write, and a different id on every clean
checkout) or invent an unpersisted id (an output that differs between
otherwise identical runs). **Orphan** is an error because it is the residue
of a deletion or rename that moved only half of a pair; hashing it would bind
an identity to nothing. In both cases the fix is a normal authoring step:
commit the pair together, or delete both.

Authored files outside a tree (`landing.css`) have no sidecar and need none:
the landing renderer reads the stylesheet directly, without an identity.

At the reconstruction base every tracked payload is paired: blog 23 payloads
and 23 sidecars, landing 2 and 2, each sidecar an object with only
`logicalId`. That is a metadata inspection, not a build or runtime proof.

## 9. Race-safe reads and platforms

### 9.1 The problem

A check followed by a separate open is a race: between "this is a regular
file" and "open it", the name can be swapped for a symlink, a FIFO (which
blocks the reader forever) or a device node (whose driver may *act* when
opened). Looking afterwards is too late — for a device, the open itself is
the side effect. The existing hasher's `Lstat` / `Open` / compare pattern
detects many swaps after the fact but cannot prevent the open. Go's `os.Root`
is no help either: it deliberately follows in-root symlinks. Neither is
accepted as proof of this profile.

### 9.2 Linux/amd64: the qualified protocol

On Linux on amd64, every checkout name the collector touches is handled like
this. That is the path components from the repository root to the package
root, the carrier, every directory and file the ordinary TypeScript-profile
selection reads (§6.1), each authored-tree directory and file, the authored
files, and the components and file of each external input (for the landing
page: `code`, `sites`, `data`, `portfolio-stats.json`, pinned from the
repository-root handle). The legacy open-by-name reader touches none of
them:

1. **Pin the name with `O_PATH`.** Open the name relative to its already-held
   parent directory handle with `O_PATH | O_NOFOLLOW | O_CLOEXEC`. An `O_PATH`
   handle refers to the object without opening it for I/O: no driver `open`
   routine runs, a FIFO does not block, and a symlink is pinned as itself
   rather than followed.
2. **Check the type before any readable open.** `fstat` the pinned handle.
   Only a regular file (or, where a directory is expected, a directory) on the
   expected device continues. Anything else stops here with
   `SITE_INPUT_ENTRY_TYPE`, having never been opened for reading. **Device
   files are never opened.** This is the first type admission of §7.4.
3. **Read-open exactly the held inode.** Obtain a readable descriptor by
   opening the pinned handle's entry through a **verified descriptor-directory
   handle**. The collector opens `self/fd` **once** with
   `openat2(<held procfs root>, "self/fd", O_PATH | O_DIRECTORY | O_CLOEXEC,
   RESOLVE_BENEATH | RESOLVE_NO_XDEV)`, and that fd-directory handle's mount id
   MUST equal the procfs root's. (The per-thread directory is deliberately not used: a
   runtime that retires threads, as Go's does, can leave it stale.) A kernel
   without `openat2` is `SITE_INPUT_UNSUPPORTED_HOST`. Each entry is then
   opened as `openat(<verified fd-dir handle>, "<n>", O_RDONLY | O_CLOEXEC |
   O_NOCTTY | O_NONBLOCK)`, plus `O_DIRECTORY` when a directory is expected,
   where `<n>` is the pinned handle's descriptor number. The open goes through
   the handle that was checked, never back through the procfs root and never
   through an absolute path string such as `/proc/self/fd/<n>`; `O_CREAT` and
   `O_TRUNC` are forbidden. Reopening through the descriptor resolves to the
   very inode already held and type-checked, whatever has happened to the name
   since.
4. **Confirm.** `fstat` the readable descriptor and require the same device
   and inode as the pinned handle, and a regular file (or directory). The
   mount-id and link-count checks of §7.1 are made on the pinned handle in
   step 2 and repeated here.
5. **Read** under the bounds of §7.3, then **revalidate** per §7.4. The final
   name-binding checks also use `O_PATH` pins, so revalidation itself never
   opens anything for reading.

"Trusted" procfs means the collector opens the procfs root **once** and keeps
that directory handle open for the whole run. It verifies the held handle
with `fstatfs` (`f_type == PROC_SUPER_MAGIC`) and by its root inode
(`st_ino == PROC_ROOT_INO`, i.e. 1). Every step-3 open goes through that held
handle, as above, rather than through a path string re-resolved on each open.
That removes the plain substitution of something at `/proc`. **Principals able
to create mounts in the build's mount namespace are outside the threat model**
of this contract: such a principal can already rearrange the whole checkout,
and the checks here (filesystem type, root inode, mount ids, `openat2`
confinement) are defence in depth against accident and ordinary races, not a
claim to resist a privileged mounter.
The held procfs handle is re-checked with `fstatfs` before each run; any change
is `SITE_INPUT_UNSUPPORTED_HOST`. If trusted procfs cannot be established, the
outcome is likewise `SITE_INPUT_UNSUPPORTED_HOST`; there is no fallback to
opening by name.

### 9.3 Every other host fails closed

| Host | Status | Behaviour |
|---|---|---|
| Linux / amd64 | Qualified protocol (§9.2) | Reads proceed |
| Android (any architecture) | Unsupported | Refused **before any I/O** |
| Linux / other architectures | Unsupported until #20886 | Refused before any I/O |
| Windows | Unsupported until #20886 | Refused before any I/O |
| Darwin (macOS) | **Blocked** (#20886) | Refused before any I/O |
| Anything else | Unsupported | Refused before any I/O |

"Refused before any I/O" means the adapter returns
`SITE_INPUT_UNSUPPORTED_HOST` without opening, statting or listing anything.

- **Android** needs a sentence of its own. Go's `linux` build constraint is
  also satisfied when the target is Android, so a file tagged only `linux`
  would compile the Linux adapter into an Android build. The Linux adapter
  and its tests MUST exclude Android explicitly, and Android MUST select the
  unsupported-before-I/O adapter.
- **Linux on other architectures** compiles, but compiling is not
  qualification. Only real, non-skipped race and refusal tests on a real host
  of that architecture qualify it.
- **Darwin is explicitly blocked**, not merely pending. The source review
  recorded in #20886 found no documented, unprivileged macOS operation that
  checks "is this a regular file" *before* a special file's open handler can
  run and then gives readable access to that same held object: `O_EVTONLY`
  can dispatch device and FIFO open handlers first, `O_NONBLOCK` is not a type
  check, descriptor duplication cannot add read access, and open-by-id and
  `fhopen` are privileged. A post-open `fstat`, a pathname recheck or a
  wrapper cannot supply the missing guarantee. Darwin stays unsupported until
  such an operation is shown on supported releases.
- A check-then-open fallback MUST NOT be added on any host merely to claim
  parity. No Mac-for-Linux or compile-for-runtime substitution counts.

Because the two sites build on all three CI operating systems today, **site
activation is blocked until #20886 closes the supported-host set** (§13). The
Linux/amd64 adapter may exist inactive before then.

## 10. Site hash

For an active site, the package hash is a new, domain-separated stream. It
**replaces** the old site-local stream (it does not append to it), so no
cache entry computed under the old layout can ever equal a new one.

Using the notation of §5.1, with `BYTES(b) = U64(len(b)) || b`:

```
SITE_MAGIC = "coding-adventures/site-inputs/package-hash/v1" || 0x00

stream = SITE_MAGIC
      || BYTES(declaration frame)                     -- §5.1, the normalized declaration
      || U64(local count)
      || for each local input, ascending by repository-relative path bytes:
             STR(repository-relative path) || BYTES(content)
      || U64(external count)
      || for each external input, ascending by repository-relative path bytes:
             STR(repository-relative path) || BYTES(content)

site hash = SHA-256(stream), 64 lowercase hex characters
```

- `v1` in `SITE_MAGIC` is the **site-policy semantic epoch**. Any change to
  what the stream means — the input set, admission rules that alter the set,
  the layout — is a new epoch and so a disjoint hash space.
- The **normalized declaration** is in the stream, alongside the
  `package.json` bytes (which are a local input). A declaration change
  therefore changes the hash twice over, and a cache entry can never outlive
  the declaration it was computed under.
- **Every byte in the stream** (the declaration frame, each local input and
  each external input) comes from the single pinned capture of §6.1, made
  under §9 and revalidated under §7.4. No byte is read by the legacy reader.
  The `package.json` content is the very buffer the declaration was parsed
  from.
- **Local inputs** are the de-duplicated set of §6.1. Paths are full
  repository-relative paths (`code/sites/blog/data/…`), so the same bytes at
  a different path, or under a different site, hash differently.
- **External inputs** are the registered external repository inputs of the
  graph key: for `unknown/landing-page` exactly
  `code/sites/data/portfolio-stats.json`; for `unknown/blog`, none (count 0).
  They are a separate, counted section so a local file can never be mistaken
  for an external one. Their role and registration are unchanged (§6.2).
- **Capture is repeated after the build.** A file can change between being
  hashed and being read, by name, by the build that follows. Before any cache
  entry is written for an active site, the collector MUST **re-capture and
  re-hash the site after the build**. If the hash differs, no entry is written
  and the run reports `SITE_INPUT_CHANGED_DURING_READ`. Cache writes are out
  of scope until activation (§13), so this rule binds the activation PR.
- The epoch isolates **only the two sites**. No other package's hash stream,
  cache identity or invalidation changes.

Literal site-hash vectors are a Stage D / activation deliverable (§15) and
will be added to this section when the collector that produces them is
reviewed; only the declaration vectors of §5.2 are normative today.

## 11. Selection and invalidation

### 11.1 What selects a site

Selection answers "which packages does this set of changed paths touch?". A
changed path selects a site's graph key when the path is:

- anything the site's ordinary selection already matches today;
- **any** path under a declared authored tree, at any depth and with any
  name — `code/sites/blog/data/**`;
- a declared authored file — `code/sites/landing-page/landing.css`;
- the carrier — `<root>/package.json`; or
- a registered external input of that key (the portfolio statistics file,
  for the landing page).

Matching is on raw repository-relative path bytes as reported by the change
source, with no OS normalization, case folding or quote decoding.

**The change source MUST deliver raw bytes.** Git's default `core.quotePath`
makes a plain `git diff --name-only` C-quote any non-ASCII name (a file
`code/sites/blog/data/ü.md` is reported as the literal text
`"code/sites/blog/data/\303\274.md"`, quotes included). Prefix matching on
that text fails, and a site whose `data/` gained an offending file is
silently *not selected*, which is the fail-open that §7 and this section exist
to prevent. Therefore the change source MUST deliver **unquoted, unescaped raw
path bytes, NUL-delimited**: `git diff --no-renames --name-status -z`, or
something equivalent that never quotes, escapes or re-encodes a path (the Go
tool's change source is exactly this form). An implementation whose change
source can quote, escape or re-encode paths MUST NOT implement site selection
and MUST refuse active sites (`SITE_INPUT_CHANGE_SOURCE_INVALID`). A change
source that is **unavailable, fails, or yields any unparseable record** (a
truncated record, a missing NUL, an empty path, an unknown status) selects
**every** active site, or refuses the run with the same code; it never selects
nothing. A legacy hash-based cache fallback, taken when the change source
gives no answer, is allowed for an active site **only** if its package-hash component is the full
§10 site hash **and** its dependency-hash component is kept unchanged. **Git is run from the repository root** (§3.4), so that
`diff.relative` configuration cannot filter or relativize the reported paths. Selection
does **not** depend on whether a path would pass admission: a change that
introduces an invalid name still selects the site, and the subsequent hash
then fails closed. Selection that skipped inadmissible paths would turn an
admission failure into a silent non-build.

### 11.2 The required behaviours

| Authored change | Change source reports | Result |
|---|---|---|
| **Addition** of a payload and its sidecar | two added paths | owner selected; hash changes (two new frames) |
| **Byte edit** of a payload or sidecar | modified path | owner selected; hash changes |
| **Deletion** of a pair | two deleted paths | owner selected; hash changes |
| Deletion of only half a pair | one deleted path | owner selected; hash **fails** (orphan or missing sidecar) |
| **Same-byte rename** within a site | old path deleted, new path added | owner selected; hash changes, because paths are framed |
| **Cross-site move** | deleted under one root, added under the other | **both** owners selected; both hashes change |
| Edit of the **declaration** | `package.json` modified | owner selected; hash changes; binding re-validated |
| Statistics refresh | external path modified | landing page selected; hash changes |
| Unreferenced file added under `data/` | added path | owner selected (intentional, §6.1) |

Renames MUST be observed unpaired — as a deletion of the old path plus an
addition of the new one (the Go tool already runs Git with rename detection
disabled) — so that both the old owner and the new owner are selected.

The declaration itself is "hashed and selected too": hashed as `package.json`
bytes and again as the normalized frame (§10), and selected because the
carrier path selects its site.

### 11.3 Recomputation authority

Sometimes the affected set must be recomputed rather than replayed — a saved
plan is missing, refused, or carries no usable site policy
(`build-plan-v2.md`). Recomputation MUST obey two rules:

1. **Independent change-range authority.** The base against which changes are
   measured comes from the caller or CI — the `-diff-base` the invoking
   workflow supplies, or equivalent CI event data — and never from a field of
   the saved plan being distrusted. A plan's `diff_base` is informational; a
   plan cannot nominate the range that would re-validate it.
2. **The working tree counts.** A committed-range diff sees only committed
   changes, but the collector reads the *filesystem*. Recomputation MUST
   either
   - include working-tree inputs in the change set, listed in the raw NUL
     form `git status -z --untracked-files=all --ignored=matching` (or
     `git ls-files -z -o` without `--directory`), run from the repository
     root. Any reported **directory** under a site root selects that site, as
     an unlisted collapsed directory could hold admitted files. The set is: **any staged, unstaged,
     untracked or ignored path that the site's local input set (ordinary or
     authored) or its external inputs would admit** — including files Git
     ignores but that sit in an authored tree, or elsewhere in the package
     where the ordinary selection would pick them up, and would be hashed; or
   - verify a **clean live snapshot**: that, for every path the site's input
     set admits, the working tree equals the revision the range ends at, with
     **no untracked or ignored file that the input set would admit**.

   If neither can be established, the site is treated as affected (or the run
   is refused); it is never treated as unaffected.

### 11.4 Old plans cannot bypass a changed declaration

A serialized plan records decisions made at some earlier moment. The rules
that stop it out-living a declaration change are specified in
[`build-plan-v2.md`](build-plan-v2.md); in summary:

- A plan that carries site-input policy is **schema 2**. Readers that support
  only schema 1 refuse it by their existing version rule, and any
  schema-1 plan that nonetheless carries a `site_input_policy` member is
  refused.
- A schema-2-capable reader validates the **live** declarations at both
  active roots before replay and compares them with the plan's claim. An old,
  missing or stale claim means *rediscover or refuse* before any cache lookup
  or execution.
- A schema-1 plan presented for a checkout whose sites are active carries no
  site-policy evidence at all, and is handled the same way.
- A binary compiled before this contract cannot detect metadata it never
  reads. This contract does not promise otherwise; it relies on the schema
  number such binaries already check, and on activation being gated (§13).

## 12. Failure outcomes

Every failure in this contract is **fail-closed**: the site is not hashed, no
cache entry is read or written for it, and its BUILD is not run on the
strength of a partial result. A diagnostic carries the code and the
repository-relative path, never file contents.

### 12.1 The four declaration cases

| Case | Example | Outcome |
|---|---|---|
| **Missing** | active root whose `package.json` has no `codingAdventures.siteInputs` | `SITE_INPUT_DECLARATION_MISSING` (inactive mode: valid "absent") |
| **Invalid** | bad JSON, wrong type, unknown member, version 2, values not in the table | the specific §3/§4 code listed below |
| **Duplicate** | two `siteInputs` members in any spelling; a second root claiming an existing graph key | `SITE_INPUT_JSON_DUPLICATE_KEY`; `SITE_INPUT_DECLARATION_BINDING_MISMATCH` or `SITE_INPUT_DECLARATION_FOREIGN_ROOT` |
| **Escaping** | `packageRoot` of `../x`, an absolute path, or another site's root | `SITE_INPUT_DECLARATION_BINDING_MISMATCH`; nothing is opened |

### 12.2 Error codes

| Code | Raised when |
|---|---|
| `SITE_INPUT_UNSUPPORTED_HOST` | The host is not qualified (§9.3), trusted procfs cannot be established or its held handle changed (§9.2), or the kernel cannot report the requested mount id, or lacks `openat2` (§7.1, §9.2). Raised before any I/O when it is a host-level refusal. |
| `SITE_INPUT_CHANGE_SOURCE_INVALID` | An active site is asked for selection by a change source that can quote, escape or re-encode paths, or the change source is unavailable, fails or yields an unparseable record and the run refuses rather than selecting every active site (§11.1). |
| `SITE_INPUT_CARRIER_UNAVAILABLE` | `<root>/package.json` is missing, is not a regular file, or cannot be read through the protocol of §9. |
| `SITE_INPUT_BYTES_TOO_LARGE` | A carrier, declaration or sidecar exceeds its raw-byte bound (§4.1). |
| `SITE_INPUT_JSON_INVALID` | Not well-formed UTF-8, a BOM, not exactly one JSON object, bad escape, lone surrogate, `\u0000`, unescaped control character, trailing bytes, or more than 65,536 members in one object (§4.2–§4.4). |
| `SITE_INPUT_JSON_DEPTH` | Nesting deeper than 64 (§4.3). |
| `SITE_INPUT_JSON_DUPLICATE_KEY` | Two members of one object decode to the same name (§4.4). |
| `SITE_INPUT_DECLARATION_MISSING` | An active root has no declaration (§3.5). |
| `SITE_INPUT_DECLARATION_MALFORMED` | A member is missing or of the wrong type; an integer token is malformed; an array is unsorted or repeats an element; `codingAdventures` or `siteInputs` is not an object. |
| `SITE_INPUT_DECLARATION_UNKNOWN_MEMBER` | The declaration has a member outside §3.2. |
| `SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED` | `version` is a well-formed integer other than `1`. |
| `SITE_INPUT_DECLARATION_BINDING_MISMATCH` | The decoded values are not the table row for the canonical root the carrier was read from (§3.3, §3.4). |
| `SITE_INPUT_DECLARATION_FOREIGN_ROOT` | A declaration is present at a `code/sites/<name>` root outside the closed table; a `.git` entry of any type lies between the repository root and the package root, on an external input's path, or in the bounded site walk; or the repository root is inside another worktree or is a submodule (§3.4). |
| `SITE_INPUT_TREE_UNAVAILABLE` | A declared authored tree or authored file is missing or of the wrong type (§6.1, §7.1). |
| `SITE_INPUT_ENTRY_TYPE` | An entry is a link, reparse point, special file, on another device or on a mount id other than the repository root's, or a captured regular file has a link count other than one, or an ordinary-area entry is a link or special file (§6.1, §7.1). |
| `SITE_INPUT_NAME_INVALID` | A name is not drawn from the portable ASCII set, fails the portable-name rules, is a generated-directory name, is a hidden non-sidecar, collides under case folding, or its path is too long (§7.2). |
| `SITE_INPUT_LIMIT_EXCEEDED` | Depth, entry, name-byte, per-file or aggregate budget exceeded, including a delivered sentinel byte (§7.3). |
| `SITE_INPUT_CHANGED_DURING_READ` | A snapshot or name binding differs at revalidation, or a read length differs from the admitted size (§7.4). |
| `SITE_INPUT_SIDECAR_INVALID` | A sidecar fails §8.2 for a reason not already covered by a `SITE_INPUT_JSON_*` or size code. |
| `SITE_INPUT_SIDECAR_MISSING` | A payload has no adjacent sidecar (§8.3). |
| `SITE_INPUT_SIDECAR_ORPHAN` | A sidecar has no adjacent payload (§8.3). |

Plan-level codes (`PLAN_SITE_POLICY_*`) are defined in `build-plan-v2.md`.

When several things are wrong, the first failure in this order is reported:
change-source admission (selection phase, §11.1); host support; carrier availability and size; JSON admission; declaration
presence, shape, version, unknown members, binding; tree and file
availability; entry type, names and limits in sorted traversal order; sidecar
bytes; pairing; revalidation. The order makes diagnostics reproducible across
implementations; it is not a promise that later checks ran.

## 13. Activation is out of scope

This document, and Stages A–D built on it, leave **everything inactive**. No
live discovery, hashing, change selection, cache, plan or CLI path calls the
new code, no site `package.json` gains a declaration, and the two
`package_exact_inputs` rows keep governing both sites exactly as today.

Activation is a **later, single, atomic change** that, in one reviewed PR:

- adds the two declarations of §3.1 to the two site `package.json` files;
- marks the two roots declaration-governed in the registry and removes the
  two superseded per-content rows (and only those; the `products` row is not
  touched, §16);
- regenerates policy digests and every port's registry projection **once**;
- switches the site hash to §10 and the plan to schema 2.

Its prerequisites also include bringing the Go tool's change-source fallback
into line with §11.1 (§14), and the post-build re-capture of §10. The
remaining prerequisites are all outside this document: the inactive bridge proven
in every affected runtime reader and in the neutral corpus (§14); the plan
replay and cache gate (#20851, #20921); the supported-host set closed
(#20886); and the products decision (#20889).

**After activation, an ordinary new post needs zero central registry or
fingerprint edits**: a payload and its sidecar under `data/`, and nothing
else. That property is the acceptance test of the whole feature (§15, PR 8).

## 14. Runtime readers

"Twenty-three source-language profiles" is not "twenty-three runtime
implementations", and a serializer class is not a plan consumer. What each
front door must do is decided by what it actually does at its CLI call sites:

- **Go** is the plan producer and the consumer in controlled CI, built from
  the same checkout as the plan it reads. It carries the full implementation.
- **Python, Ruby and Swift** expose end-to-end plan consumption and accept
  plans up to schema 1 today. Before activation each MUST either implement
  schema 2 with live declaration validation, or refuse active-site plans
  explicitly (its existing "version higher than supported" rule already does
  the latter for schema 2).
- **C# and F#** (`build-tool-csharp`, `build-tool-fsharp`, which a
  directory-name search for `build-tool` alone misses) are in scope: the issue
  trail records that C# has exact site source selection and that F# shares
  its engine.
- **Every other port** that projects the source-input registry must take the
  one-time projection update at activation and must not treat a site root as
  declaration-governed unless it implements this contract.
- **Process-free conformance cores** get *normalized vectors* (declaration
  frames, digests, admission cases, later site-hash cases). They do not get
  an npm loader or a filesystem walker.

**Change source (§11.1).** A port may implement site selection only if its
change source delivers raw, NUL-delimited, unquoted paths with renames
unpaired. Checked against the code on this branch (`git grep` of each port's
`git diff` invocation):

- **Go**'s output format complies today: `git diff --no-renames
  --name-status -z` (`internal/gitdiff/gitdiff.go`). Its failure *detection*
  now does too: `parseNameStatus` returns an error for a truncated record, an
  empty path or a stray NUL, `GetChangedFilesWithStatus` returns
  `(nil, nil, err)` when Git fails, and an empty diff is a distinct,
  successful `([]string{}, ChangeStatuses{}, nil)` that selects nothing. (An
  unknown status letter is still accepted.) Its failure *behaviour* does
  **not** yet comply: on an error `main.go` (the `Git diff unavailable`
  branch) still falls back to the hash-based cache, now with a loud `ERROR:`
  line. A pre-activation item: for an active site that path must select every
  active site or refuse, or use the full §10 site hash as its key, as §11.1
  requires.
- **Swift** passes `--name-only -z`, so its paths are raw and NUL-delimited,
  but it omits `--no-renames`, so a rename reports only the new path and the
  old owner is not selected (§11.2). It needs `--no-renames` before it may
  handle active sites.
- **C#**, **Elixir**, **Python**, **Ruby**, **Rust**, **TypeScript**,
  **Haskell** and **Perl** use plain `git diff --name-only` with no `-z`, so
  a non-ASCII path arrives C-quoted. They need a `-z` change source before
  they may handle active sites; until then they MUST refuse them.
- The remaining ports (Dart, Java, Kotlin, Lua, OCaml, F#) showed no
  `git diff` invocation of their own in that search and are treated as not
  satisfying the requirement until one is shown.

A reader that cannot honour active-site policy MUST refuse, visibly. Silent
fallback to the old per-file rows after they are removed would hash a site
with no authored inputs.

## 15. PR decomposition and acceptance witnesses

Each step is its own reviewed PR, spec-first, with security review before
push. Steps 2–6 add code with **no live caller**.

| # | PR | Scope | Acceptance witnesses |
|---|---|---|---|
| 1 | **This spec** | `build-tool-site-inputs.md`, `build-plan-v2.md`. No code, tests or fixtures. | Fresh design and security review accept the text. Both §5.2 vectors reproduce from Appendix A by an independent run. Every JSON example parses under §4. |
| 2 | **Stage A** — pure declaration parser and digest | A pure function from raw declaration bytes plus the expected canonical root to a validated, immutable declaration and its digest. No file loading, tree walking, cache or plan access. | Both literal frames and digests of §5.2 match byte for byte, checked against independently computed goldens. Reordered and `\u`-escaped spellings give the same digest. Every row of §4 and §3.3 has a rejecting case: over-bound bytes, decoded duplicates, unknown member, each malformed integer spelling, unsupported version, each binding mismatch including a copied declaration. Every failure returns the zero value. New-package statement coverage above 95%; `go vet` clean; compiles for Windows and Darwin. |
| 3 | **Stage B** — pure carrier and sidecar byte parsers | Bytes of a `package.json` to "absent" or the raw declaration span; bytes of a sidecar to a logical id. Still no filesystem. | Depth 64 accepted and 65 refused; size bound exact at *n* and *n + 1*; invalid UTF-8, BOM, lone and reversed surrogates, `\u0000` refused; escaped duplicate keys refused anywhere in the carrier; absence is data, not an error; sidecar with zero, one, and two (escaped) `logicalId` members; `createdAt`/`note` accepted, any other member refused. Coverage above 95%. |
| 4 | **Stage C** — descriptor-safe reads | The Linux/amd64 pinned-inode reader for one carrier, and the unsupported-before-I/O adapter everywhere else. | Real, non-skipped tests for symlink, FIFO and name-swap refusal; a character-device case that proves no readable open occurs (it may skip only where the test host denies `mknod`, and must say so). Android selects the unsupported adapter, shown by source selection and a package build. Unsupported hosts perform no I/O. Compile-only checks for other targets are labelled as such. |
| 5 | **Stage D** — authored-tree/CSS collector and pairing | Whole-tree capture, portable names, bounds, sentinel, snapshots, pairing, immutable facts; **the collector also covers the ordinary TypeScript profile for site roots** (selection rules applied over the same pinned reads, the carrier buffer shared with the declaration parse, the external input reached from the repository-root handle, no descent into authored trees), so that no byte of an active site is read by the legacy reader; exposed only through an **inactive hasher wrapper** that supplies the canonical generated-directory policy. | Each bound refused at limit + 1; paged reads charge raw name bytes before validation; sentinel byte detected; first snapshot preserved and end revalidation catches replace, grow, add and remove; missing and orphan sidecars refused; generated-name and hidden non-sidecar entries refused, not skipped; non-ASCII names, nlink above one, bind-mounted entries and nested `.git` entries refused; the overlap file captured once; the external input swapped mid-read detected; `landing.css` captured as an exact file. No live caller exists (shown by a call-site search). Site-hash vectors added to §10. |
| 6 | **#20921 schema-2 decoder, then #20851 replay gate** | The data-only `site_input_policy` decoder; then live validation on replay, affected-set recomputation and the site hash epoch. | Decoder: byte bound exact; ordered two-entry claim; digest claims checked by projecting through the Stage A parser. Gate: fresh discovery versus replay agree; removed or changed declaration refuses; a schema-1 plan on an activated site refuses; a schema-2 plan on a schema-1 reader refuses; stale cache entries miss; strict workers fail instead of falling back. Exact legacy shell commands, dependencies and the landing statistics relation are unchanged. |
| 7 | **Activation and registry projection** | The single atomic change of §13. | Requires #20886 closed and #20889 decided. Differential test: the admitted input set equals the union of the old per-content rows and the ordinary inputs for the tracked tree. Real site builds and every existing product assertion pass on every supported host. Projections and digests regenerated once. Pre-activation items proven: the Go change-source fallback no longer drops to a non-§10 cache key (§14); a file changed between hash and build writes no cache entry and reports `SITE_INPUT_CHANGED_DURING_READ` (§10). |
| 8 | **First content-only acceptance change** | One new blog post: a payload and its sidecar. | The diff touches only `code/sites/blog/data/`. `unknown/blog` and nothing unrelated is selected; its hash changes; the site builds and its route exists. **Zero** registry, fingerprint, projection or build-tool edits. |

## 16. Open items and non-claims

- **Products (#20889).** `code/sites/products` has its own per-content row and
  reproduces the fan-out problem, but its inputs differ: prose pages and a
  wayback collection are read without sidecars, and its renderer consumes
  further external inputs. It is deliberately outside the closed table of
  §3.3. Extending this contract to it is a separately versioned addition with
  its own vectors; nothing here may be read as covering it.
- **Hosts (#20886).** Only Linux/amd64 has a qualified read protocol. Windows
  and other Linux architectures are unqualified; Darwin is blocked.
- **Freshness mechanics (#20851).** §11.3 fixes the *authority* rules. The
  exact evidence a consumer accepts for "same revision, same range" is
  settled with the replay gate.
- **No runtime claims.** This document is a specification. It asserts no
  measured behaviour, no speed-up, and no host qualification.

## Appendix A (informative): vector script

The vectors in §5.2 were generated by this script (Python 3, standard library
only). Running it prints both frames and digests exactly as shown there.

```python
import hashlib
import struct

MAGIC = b"coding-adventures/site-inputs/declaration/v1\x00"


def u64(n):
    return struct.pack(">Q", n)


def text(s):
    raw = s.encode("utf-8")
    return u64(len(raw)) + raw


def listing(items):
    return u64(len(items)) + b"".join(text(item) for item in items)


def frame(version, graph_key, package_root, profile, trees, files):
    return (
        MAGIC
        + u64(version)
        + text(graph_key)
        + text(package_root)
        + text(profile)
        + listing(trees)
        + listing(files)
    )


VECTORS = [
    ("blog", 1, "unknown/blog", "code/sites/blog", "typescript", ["data"], []),
    (
        "landing-page",
        1,
        "unknown/landing-page",
        "code/sites/landing-page",
        "typescript",
        ["data"],
        ["landing.css"],
    ),
]

for label, *fields in VECTORS:
    data = frame(*fields)
    print(label)
    print("  frame_bytes  " + str(len(data)))
    encoded = data.hex()
    for start in range(0, len(encoded), 64):
        print("  " + encoded[start : start + 64])
    print("  sha256       " + hashlib.sha256(data).hexdigest())
```

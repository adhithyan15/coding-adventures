# VER37 — Contract packages, shattering test kits and per-action rebuilds (TypeScript first)

| | |
|---|---|
| **Status** | Draft for owner review, **r2**, 2026-12-23 (§14). Specification only: nothing here is implemented, and no code lands with it. Warrant and JSON fragments are **sketches** that no checker has run. |
| **Layer** | Warrant's interface face (what a contract is, and what is generated from it) and the Kiln plugins that enforce the split and decide rebuilds. |
| **Builds on** | [VER04](VER04-warrant-language.md), [VER04g](VER04g-typescript-warrant-compiler.md) (the TypeScript compiler), [VER04m](VER04m-warrant-stateful-objects.md) (protocols, mode P), [VER04n](VER04n-warrant-opaque-types.md), [VER33](VER33-warrant-algorithm-definition-language.md); refinements from [LANG23](LANG23-refinement-types-and-solver-tier.md) and [TW05](TW05-self-hosted-refined-compiler.md); [KILN17](KILN17-plugin-pipeline.md) (hooks, steps, `kiln.deps/1`); [build-tool-package-inputs.md](build-tool-package-inputs.md) (the per-package input log). |
| **Extends by reference, never edits** | [KILN07](KILN07-changelog-package-pilot.md) (change shards), [KILN12](KILN12-change-checkpoint-descriptor.md) (compaction checkpoints), [KILN04](KILN04-traced-read-sets.md) (traced reads), KILN08 and KILN09. |
| **Proposes** | A small KILN17 amendment (§7.2): the shape of `kiln.deps/1` with an optional justification, a new `kiln.imports/1`, and a built-in `actions` step on `declare`. KILN17 itself is not edited. |
| **Supersedes for this work** | VER36 r6 (unpushed, in `.claude/worktrees/spec-cutoff`): its error model, doubles and conformance ideas are reused; its package names, per-caller views and cutoff coupling are not (§13). KILN21 is superseded except for its watermark idea, which may be salvaged later. |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Intent and the owner's decisions

### 1.1 What this is for

**First, make Hyrum's Law impossible.** Hyrum's Law says that with enough users, every observable
behaviour of an implementation will be depended on by somebody, whatever the interface promised.
This spec attacks it in two layers.

- **Structurally**, a consumer cannot reach implementation code at all: no dependency edge, no
  import, no relative path into it. What it cannot see, it cannot depend on.
- **Behaviourally**, a consumer is tested only against generated doubles that *shatter*
  everything the contract does not promise: ordering, timing, aliasing, error choice, error text,
  extra fields and more. A consumer that relies on unpromised behaviour fails in its own tests,
  in its own pull request.

What slips through can surface at a composer, where it is classified as a composer bug or caller
reliance (§8.6); §12 says plainly what remains possible.

**Second, make Kiln's rebuild decisions structural**, read from the graph with no cutoff logic.
An interface change rebuilds its test kit, every implementation, every consumer and the composers
above them. An implementation's internal change rebuilds that implementation and the composers that
import it, and nothing else. A composer that fails while the implementation's conformance passes
means the composer is wrong or a caller relied on behaviour the contract never promised: fix that
code, never by bending the implementation to it. Inside a package
the unit of rebuild is the **action**: a data file that one action reads rebuilds that action only
(§8).

### 1.2 Owner decisions

Every row below is binding. The owner's words, verbatim, on **2026-12-22** (VER36 r6 §0.1): "tests
cannot depend on the real one. Only the actual application or something that is composing all of
this can depend on the actual implementation. Everyone else gets mocks, spies, stubs and hostile
inputs and others"; and, after VER36 round 2, commit generated code with a regeneration check. On
**2026-12-23** (the restart): "Factories 1000% have their own interfaces"; "I don't want a
situation where a single class can have multiple implementations [...] We can separate them out by
responsibility"; "we can have infinite number of implementations per interface. But all of them
should live in their own packages [...] I should be able to hand it to them"; "We should definitely
commit the interfaces and test kit. They are not ephemeral"; "if something breaks you know that
someone has snuck in a Hyrum's law change. And we need to fix that caller"; "the justification text
should be somewhere Kiln can read it and reason over it"; and "I do not want to keep a static list
as a registry. It will become a merge conflict point. Instead, every package must have changelogs
and the change logs act as an append only log with things like tombstones".

| # | Decision | Where |
|---|---|---|
| D1 | Stop Hyrum's Law anywhere in the repo, TypeScript first, with a smaller scope than VER36. The split must be achievable in every language; Perl and Lua get a typed dialect if needed; Twig-style refinements should reach other languages. | §1, §11 |
| D2 | Roles by name: `*-contracts` and `*-test-kit` are generated by Warrant and **committed**; `*-implementation` belongs to its author (see D14). | §2, §3.8, §6 |
| D3 | Consumers depend only on contracts. Only composers import implementations. A composer is anything that builds objects: an app, or an intermediate package taking N things and returning an interface. | §2 |
| D4 | Factories always have their own interfaces. | §2.4, §4.4 |
| D5 | An import of an implementation needs a written justification, checked by a lint. | §7.2 |
| D6 | One class implements one interface. Any number of implementations per contract, each in its own small package that can be handed to someone outside the repo. | §7.5, §7.6 |
| D7 | The test kit provides mocks, stubs, doubles, spies, hostile and fuzzed vectors, and any randomisation that breaks reliance on unpromised behaviour. | §5 |
| D8 | Implementation authors implement however they like and test their internals behind the interface. | §6 |
| D9 | Kiln stays language-agnostic, like webpack. Language packs normalise native metadata into neutral facts: `kiln.deps/1` edges with an optional `justification {reason, issue}`, stored for npm in `package.json`. A language-neutral contracts-policy plugin enforces the rules through `verify` and `gate`. Roles come from name suffixes. | §7 |
| D10 | No new cutoff semantics; KILN17's `cutoff` hook stays disabled. | §8.7 |
| D11 | Inputs and outputs are derived from each package's append-only change log, with tombstones and compaction; no static registry. The unit of rebuild is the action. Keys come from output digests. Shards may declare rules or patterns that expand from the tracked file listing. Traced reads verify declarations; an undeclared read is an error. | §8 |
| D12 | KILN07 and KILN12 are not edited, only extended, plus a KILN17 amendment. | header, §7.2 |
| D13 | Order: this TypeScript spec with the in-memory file system as acceptance; the blog as second pilot; the proof step per language; KILN21 r7 parked. | §9–§11 |
| D14 | "Warrant doesn't re generate implementations. We can add a flag or something for it to generate stub implementation in a given language." A stub is written only on explicit request, once; there is no create-if-missing. | §3.6, §6.1 |
| D15 | The TypeScript lexer and parser are generated from `code/grammars/warrant/` by the repo's grammar tooling, in their own small package; a separate package emits from the AST. | §3.7, §11 |
| D16 | "We can have composition in packages as well. So, I won't restrict it to programs. I am fine with *-composition packages being the only one that can import implementations." Correction, same day: "Apps already go through packages as they are just packages. Programs are often test programs. I wouldn't read too much into the naming." So `*-composition` is the only composer role, wherever it lives, and every implementation import still needs a justification. | §2.2 R6 |
| D17 | "Export a factory in the implementation package and have the interface be in the contracts package." One package per implementation of a contract; concrete classes are not exported. | §6.1, §7.5 |
| D18 | The canonical `.warrant` source lives in `code/specs/contracts/<contract>/`, or in the package that owns its subject when that package is published as an archive of its own directory (UI95 §2: a Mosaic component's contract is `src/<Export>.warrant`). | §3.1 |
| D19 | "I want to eventually retire required_capabilities.json but for historical reasons we need it here. But in the future, you would import file::env into Warrant or have Warrant files specifically for that so that the interface you get injected for accessing the file system and others is very narrow and you cannot do anything outside of that." | §12.1 |
| D20 | "I am definitely interesting in building my own versions of typed Lua dialect and then Perl." Answers r2's Q6: no adopted dialect; our own, Lua first. | §11 L-lua, L-perl |

## 2. Package roles, naming and dependency rules

### 2.1 Roles and names

A role is read from the **last word or words** of the package's directory name. `-` and `_` are
equivalent separators. No field and no list decides it.

| Role | Name ends in | Holds | Made by |
|---|---|---|---|
| **Contracts** | `-contracts` | interfaces, branded refinement types and guards, records, error codes, factory interfaces; validation and error types are interface code, and there is nothing else | Warrant; committed; drift-checked |
| **Test kit** | `-test-kit` | doubles, shattering, hostile and fuzz vectors, the conformance suite, the composer shim | Warrant; committed; drift-checked |
| **Implementation** | `-<variant>-implementation` | one implementation of one contract, e.g. `filesystem-memory-implementation` | its author; a stub only on request (§6.1) |
| **Composer** | `-composition` (the only role; a directory such as `code/programs/` confers nothing) | code that *constructs* implementations and wires them into consumers | people |
| **Consumer** | any other name | code that *uses* contracts | people |

`<variant>` is one or more lowercase words (`memory`, `node-fs`, `blockchain-git`). The
directory spelling follows each language's existing convention:

| Lane | Spelling |
|---|---|
| Elixir, Ruby, Lua | `filesystem_contracts`, `filesystem_test_kit`, `filesystem_memory_implementation`, `blog_storage_composition` |
| TypeScript, Python, Rust, Go, Perl and the other lanes | `filesystem-contracts`, `filesystem-test-kit`, `filesystem-memory-implementation`, `blog-storage-composition` (import names follow the language, e.g. `filesystem_contracts` in Python) |

### 2.2 The rules

The **closure** of a package P is P's direct edges of every kind (runtime, dev, peer, optional,
build), followed transitively through runtime, peer and optional edges: everything P's build or
tests can load. Edges are classed `package`, `toolchain` or `test-support` by the language pack
(§7.2, A1).

| # | Rule | Checked by | Overridable? |
|---|---|---|---|
| R1 | A `*-contracts` package depends at runtime only on other `*-contracts`; its dev edges are `toolchain` or `test-support`. | policy | No |
| R2 | A `*-test-kit` has edges only to contracts and to `test-support` and `toolchain` packages. | policy | No |
| R3 | No `*-implementation` is in the closure of a `*-contracts` or `*-test-kit`. | policy | No |
| R4 | A `*-implementation` depends on contracts (its own and its collaborators') and, as dev edges, on test kits. No implementation or composer is in its closure; collaborators arrive through factory parameters typed by contracts (CLAUDE.md rule 16). | policy | No |
| R5 | Every edge whose target is, or whose target's closure contains, a `*-implementation` needs a **justification** (§7.2). Dev edges count: tests cannot depend on the real one. | policy | It *is* the justification |
| R6 | **Only a composer may hold such an edge**: a `*-composition` package, wherever it lives (D16). Location, for example `code/programs/`, confers no composer status. A justification on any other package is refused (`VER37_NOT_A_COMPOSER`), whatever it says. | policy | No |
| R7 | Every contract with constructible objects declares a factory port. | Warrant checker (W3708) | No |
| R8 | A composer library's public surface returns only contract types; it never exports an implementation value or type. | TypeScript type-aware lint | No |
| R9 | Composer logic is tested against doubles: for each contract whose implementation it holds, a composer has a dev edge to that test kit and a test that imports it, and it calls implementation factories only in its wiring module (`src/wiring.ts`, or a program's entry file). | policy and type-aware lint | No |

Depending on a composer library needs a justification (R5), which only a composer can give (R6),
so consumers never import composers.

### 2.3 Composers

**Applications are ordinary packages** (D16): an app wires implementations only through
`*-composition` packages, or by being named `*-composition` itself. **Composer packages**
named `*-composition` take N contracts and return an interface, for example
`composeBlogStorage(deps): BlogStorageFactory` built from a memory file system and an LRU cache.
A composer's own logic is tested against doubles (R9). Its integration tests run real
implementations, which is where a slipped-through reliance can show up (§8.6), and SHOULD wrap
them in the test kit's shatter shim. The shim shatters less than a double does (§5.8).

### 2.4 Factory interfaces

Every object a consumer needs but cannot build comes through a factory interface declared in the
contract (D4, R7). A consumer needing one file system per tenant takes a `FileSystemFactory`
(`import type` from `filesystem-contracts`) and never names an implementation. The expression
`createMemoryFileSystemFactory()` is written only in a composer's wiring module. Factories are
ordinary ports, with their own promises ("each `create` returns an independent, empty file
system"), doubles and conformance tests.

## 3. The Warrant surface for defining interfaces

### 3.1 Where a contract lives

The canonical source is language-neutral, `code/specs/contracts/<contract>/<contract>.warrant`,
with literal vectors in `vectors/` beside it (specs first, repo standard 8). Every generated
package carries a byte copy as `contract.warrant`, so a package handed to someone describes itself
(location: D18).

**Amended 2026-12-25 (UI95 decision Q2).** A contract whose subject lives in a package
published as an archive of its own directory is kept in that package, so it travels in the
archive; an outside publisher has no `code/specs`. A Mosaic component's contract is
`src/<Export>.warrant` beside its `.mil`. The language-neutral rule is the same: one canonical
source, byte-copied wherever else it is needed.

### 3.2 A sketch

The header is `v2 profile interface`, and `port` is VER04z G4's construct. This is a sketch.

```text
warrant filesystem v2 profile interface

refine Name      = Text where 1 <= len_utf8(x) <= 255 and not contains(x, "/")
                         and x != "." and x != ".." and not contains(x, "\u0000")
refine Path      = Text where len_utf8(x) <= 4096 and absolute_portable_path(x)
refine FileBytes = Int 0 268435457                  -- TW05 (Int lo hi): lo <= x < hi

record Limits
  max_file_bytes: FileBytes
  max_entries: Int 1 65537
variant Kind = file | directory
record Stat
  kind: Kind
  size: FileBytes

error FileSystemError                               -- explicit, append-only codes
  NOT_FOUND = 1   ALREADY_EXISTS = 2   NOT_A_DIRECTORY = 3   IS_A_DIRECTORY = 4   NOT_EMPTY = 5
  LIMIT_EXCEEDED = 6 (limit: LimitKind)
  INVALID_ARGUMENT = 7 (refinement: RefinementId)

port FileSystem
  promise concurrency: linearizable
  op readFile(path: Path) -> Result<Bytes, FileSystemError> async
    errors NOT_FOUND, NOT_A_DIRECTORY, IS_A_DIRECTORY, INVALID_ARGUMENT
    promise result: fresh
  op writeFile(path: Path, data: Bytes) -> Result<Unit, FileSystemError> async
    errors NOT_FOUND, NOT_A_DIRECTORY, IS_A_DIRECTORY, LIMIT_EXCEEDED, INVALID_ARGUMENT
    promise input data: copied_at_call
    promise partial: all_or_nothing
  op readDir(path: Path) -> Result<List<Name>, FileSystemError> async
    errors NOT_FOUND, NOT_A_DIRECTORY, INVALID_ARGUMENT
    promise result: fresh                           -- no order row: order is UNSPECIFIED
  op stat(path: Path) -> Result<Stat, FileSystemError> async
  op makeDir(path: Path) -> Result<Unit, FileSystemError> async
  op remove(path: Path) -> Result<Unit, FileSystemError> async
  -- (errors rows of stat, makeDir and remove omitted from the sketch)

port FileSystemFactory
  op create(limits: Limits) -> FileSystem
    promise result: fresh                           -- each call: independent and empty

state FsModel of FileSystem                         -- VER04m mode P: abstract state
  nodes: Map<Path, Node>                            -- Node = file(data: Bytes) | directory
  step writeFile(s, path, data):
    rejects not is_directory(s, parent(path)) with NOT_FOUND
    rejects len(data) > s.limits.max_file_bytes with LIMIT_EXCEEDED(limit: file_bytes)
    = (s with nodes[path] = file(data), Ok(unit))
```

`async` marks an operation whose TypeScript form returns a `Promise`. Types, `example` and `claim`
keep their VER04 and VER04j meanings.

An interface can place `example Name:` and `claim Name:` among its
left-margin declarations. Each declaration takes one indented expression
using the existing Warrant expression grammar. W1 recognises the declarations
and their bodies. The interface checker and generated test kit establish
their meaning and evidence in the later verification stages.

### 3.3 Promises: silence means UNSPECIFIED

A promise is a closed keyword row on a port or operation, such as `order: ordered_by <key>` or
`result: fresh`. A dimension with no row is **UNSPECIFIED**, and the test kit shatters it. There
is no way to write "unspecified": it is what silence means. §5.3 lists every dimension, its promise
forms and what the doubles vary when it is unpromised. Two dimensions are special: error text is
**never** promisable (§4.3), and a float result with no `tolerance` row is refused (W3704), because
"any float" is not a useful contract.

### 3.4 Refinements, Twig-style

The vocabulary is LANG23's, spelled after TW05: `Int 0 128` is `(Int 0 128)`, `0 <= x < 128`;
`Int 1 _` is `(Int 1 _)`; `Member Kind file directory` is `(Member ...)`; `Text where <pred>` is
`(where Text <pred>)` with `x` the checked value; `refine Name = ...` is `(type Name ...)`.
Predicates use VER04 §4's pure model functions and a small reviewed prelude (`len_utf8`,
`contains`, `absolute_portable_path`); they cannot call implementation code.

LANG23 gives each refinement obligation three outcomes: proven safe, proven unsafe, unknown.
TypeScript has no solver, so every refinement takes LANG23's **lenient** path: unknown becomes a
runtime check, and the brand is the static token that the check ran (§4.2).

### 3.5 Checker rules for the interface profile

| Code | Rule |
|---|---|
| W3701 | Every operation lists the error codes it may return; an unlisted code fails conformance. |
| W3702 | Codes are explicit, unique and append-only. Removing, renumbering or reusing one is a weakening (§6.2). |
| W3703 | An error field is one of a closed list: `Bool`, a bounded `Int`, a fieldless variant, or `RefinementId`. Everything else is refused, including `Text`, `Bytes`, a refinement of `Text`, and any record or list, so errors carry no input (CWE-209). |
| W3704 | A float result without a `tolerance` row is refused. |
| W3705 | Names that change language protocols are refused: `then`, `toJSON`, `toString`, `valueOf`, `constructor`, `__proto__`, `prototype`, plus VER36 §3.2's per-lane lists. |
| W3706 | **Warning, oversized interface:** more than 8 operations on a port, or 5 parameters on an operation, suggests a split by responsibility. |
| W3707 | `rejects` rows MAY overlap with different errors; the choice is then UNSPECIFIED unless `errors: first_in_listed_order` is promised. |
| W3708 | A port with constructible objects and no factory port is refused (D4, R7). |
| W3709 | Capability parameters, path literals and host names are refused (CLAUDE.md rules 17–18); host authority stays with implementations and composers. |

### 3.6 What Warrant generates

Ordinary generation writes the contracts package and the test kit (which holds the conformance
suite), and nothing else: **never an implementation package** (D14). The last column applies only
under the explicit scaffold flag (§6.1).

| From | Into `*-contracts` | Into `*-test-kit` | Only with `--scaffold-implementation` |
|---|---|---|---|
| `refine` | brand, `is`, `parse` | boundary and just-outside generators | — |
| `record`, `variant` | readonly types, frozen constructors | value generators, extra-field shattering | — |
| `error` | codes, `ContractError` subtype, `isXError` | every-code scheduling | — |
| `port` | interface, entry validators | stub, spy, mock, hostile double, shim | one class per port, bodies throwing `UNIMPLEMENTED`, and the factory |
| `promise` | doc comments | the shattering table | — |
| `state`, `step`, `example`, `claim` | — | model-backed fake, conformance suite | — |
| the contract | `package.json`, `warrant.lock.json`, `tsconfig*.json`, `BUILD`, `BUILD_windows`, `README.md`, `CHANGELOG.d/`, `required_capabilities.json` (no grants), `contract.warrant` | the same | `package.json`, `tsconfig*.json`, `BUILD*`, `README.md`, `CHANGELOG.d/`, `required_capabilities.json`, `tests/conformance.test.ts` |

The generated guards and `ContractError` are **interface code**: they sit in the contracts package
and implement no port. So ordinary generation keeps VER33 §3.1 ("Warrant produces tests, never
implementations") true; the scaffold flag is a named, opt-in exception.

### 3.7 Front end and emitter (D15)

| Package | Holds |
|---|---|
| `code/packages/typescript/warrant-syntax` | lexer and parser **generated** from `code/grammars/warrant/{warrant.tokens,warrant.grammar}` by `grammar-tools` (`compile-tokens`, `compile-grammar`), as `typescript-lexer` and `typescript-parser` were; a `--check` regeneration test; an AST; and only the small hand-written layer a grammar cannot express |
| `code/packages/typescript/warrant-emitter` | checker (§3.5), emitter for `*-contracts` and `*-test-kit`, drift `--check`, the opt-in scaffold, and the `warrant` command |

The hand-written layer is source admission and layout token origins (VER04a, VER04b) and the
legality of header words, which the grammar cannot see. The existing hand-written parser in
`typescript/warrant-compiler` is v0 only and refuses every profile header
(`UnsupportedProfile`, `warrant.ts`). It stays until the generated front end passes its tests,
then is retired. Agreement is checked against shared fixtures:

- **`warrant-layout-v1`**: admission errors, byte ranges and layout tokens equal to the Rust and
  Go readers' `expected.json`;
- **`warrant-syntax-v1`** and new interface-profile cases: accept/reject and subtree witnesses
  against the Rust parser. Go has a layout front end only (VER04z), so it takes no part here.

Grammar edits also move the Rust crate's embedded grammar and pins (grammar README), so they land
together. New words (`port`, `promise`, `refine`, `record`, `variant`, `state`, `step`, `async`,
`errors`) are **contextual**, not reserved, so every existing document parses as before.

### 3.8 Regeneration and drift

Generated packages are committed (D2), so reviewers read what consumers compile against. The
**drift** check regenerates each from the canonical source with the generator at head and
compares. The set is exact:

| Files in a generated package | Check |
|---|---|
| `package.json`, `warrant.lock.json`, `tsconfig*.json`, `BUILD`, `BUILD_windows`, `README.md`, `required_capabilities.json`, `contract.warrant`, `CHANGELOG.d/_meta.md`, `src/**`, `tests/**`, `fixtures/**` | byte for byte; a missing file differs |
| `CHANGELOG.d/kiln-*.json` | by **replay**, not bytes: history is append-only and cannot be regenerated. Existing shards are unmodified, and the replayed `@actions:` declaration equals the one the generator wants |
| `package-lock.json` | not generated, not compared; `npm ci` in `BUILD` fails if it disagrees with `package.json` |
| any other tracked file | refused as extra |

A difference is `VER37_GENERATED_DRIFT`; the fix is always "regenerate and commit". Whoever
regenerates runs the generator, then `npm install --package-lock-only --ignore-scripts`, and
commits both. The generator appends an `@actions:` shard only when replay gives a different
declaration from the one it wants; two PRs doing so for one key leave two tips, which replay
refuses until one regenerates. Ordinary generation never opens a `*-implementation` directory.

**Selection on today's build tool.** A `.warrant`-only edit selects nothing there: the canonical
source is under `code/specs/` (which discovery skips), the Go build tool does not implement
`@inputs:`, and §10 forbids new rows in `repository_inputs.go`. A generator change has no edge
either. So slice **G0** adds a required CI step, `code/scripts/check_contract_drift.py`, that runs
on **every** PR, independently of build selection. It finds sources and packages by path and suffix
(no list), runs `--check` over all of them, and fails on a source without its packages or a
generated package without its source. Once the regenerated files are committed, ordinary
selection rebuilds dependents. Under Kiln, the drift action's declared inputs (the `.warrant`
directory and the generator, §8.2) replace the sweep.

## 4. The generated `*-contracts` TypeScript package

### 4.1 Layout and `package.json`

`code/packages/typescript/filesystem-contracts/` holds the generated files of §3.6, plus
`src/index.ts` (the only entry: explicit named re-exports, no `export *`), `src/refinements.ts`,
`records.ts`, `errors.ts`, `ports.ts`, `enter.ts`, and `tests/generated.test.ts`, which imports the
built `dist/` and checks that the guards accept every boundary value and refuse every just-outside
one.

```json
{
  "name": "@coding-adventures/filesystem-contracts",
  "version": "0.1.0",
  "type": "module",
  "main": "dist/index.js",
  "types": "dist/index.d.ts",
  "exports": { ".": { "types": "./dist/index.d.ts", "default": "./dist/index.js" } },
  "files": ["dist", "contract.warrant", "README.md"],
  "sideEffects": false,
  "scripts": { "build": "node node_modules/typescript/bin/tsc", "test": "..." },
  "dependencies": {},
  "devDependencies": { "@coding-adventures/test-bootstrap": "file:../test-bootstrap", "typescript": "^5.0.0" }
}
```

Provenance lives beside it, in `warrant.lock.json`, which no consumer reads:
`{"generated":"contracts","contract":"filesystem","source":"sha256:<hex>","generator":"sha256:<hex>"}`.
A doc-only `.warrant` edit therefore leaves `package.json` unchanged.

- **`exports` names one entry**, so Node refuses deep imports. The scan refuses them too (§7.3),
  because tests run with type stripping and a loader hook could otherwise let one through.
- **Consumers read `dist/`, never `src/`.** About 50 TypeScript packages already point `main` at
  `dist`. `tsconfig.json` is **self-contained** (no `extends`, so the package builds alone, §7.6)
  and sets `removeComments: true`, `sourceMap: false` and `declarationMap: false`, so the built
  surface has no comments or positions and keys can follow output digests (§8.3).
- **`dependencies` is empty** unless the contract refers to another contract.

### 4.2 Types, branded refinements and guards

```ts
declare const PathBrand: unique symbol;
/** An absolute, portable path (contract.warrant: `refine Path`). */
export type Path = string & { readonly [PathBrand]: true };
export function isPath(value: unknown): value is Path { /* generated from the predicate */ }
export const Path = Object.freeze({
  is: isPath,
  /** A Path, or throws ContractError(INVALID_ARGUMENT, { refinement: "Path" }), never quoting `text`. */
  parse(text: string): Path { if (!isPath(text)) throw invalidArgument("Path"); return text as Path; },
});
```

Each refinement becomes a brand, an `is` predicate and a `parse` constructor. `parse` is the only
way to obtain a branded value outside the contracts package; the `as Path` above is the one
sanctioned cast, inside generated code. Records are `readonly` interfaces with a frozen `make`
that runs every field guard; lists are `readonly T[]`; `Bytes` is `Uint8Array`, whose aliasing is
governed by promises; variants are unions discriminated on `kind`.

### 4.3 The error model

```ts
export const FileSystemErrorCode = Object.freeze({ NOT_FOUND: "NOT_FOUND", /* ... */ } as const);
export type FileSystemErrorCode = (typeof FileSystemErrorCode)[keyof typeof FileSystemErrorCode];
export const FileSystemErrorOrdinal = Object.freeze({ NOT_FOUND: 1, /* ... */ });
export type FileSystemError = ContractError<"filesystem", FileSystemErrorCode>;
export function isFileSystemError(e: unknown): e is FileSystemError { /* ... */ }
```

- `ContractError` is generated into each contracts package (no shared runtime package, so each
  stays standalone). It extends `Error`, carries `contract`, `code` and the declared fields, and
  is frozen after construction. It has **no `cause`** and accepts no error options.
- **No input in errors.** Field types are W3703's closed list, and the generated constructor checks
  each at runtime. `message` holds the code's name for humans, but it is not part of the contract:
  doubles replace it with random text, and reading it is linted (§7.4).
- **Throwing, not `Result` objects** (VER36 round 6, M-15). `Result<T, E>` becomes a return of
  `T` or a thrown `ContractError`; for an `async` operation, a `Promise<T>` that rejects. An async
  operation never throws synchronously. Callers assert on codes:
  `assert.rejects(p, (e) => isFileSystemError(e) && e.code === "NOT_FOUND")`.
- `UNIMPLEMENTED` is reserved in every contract for stubs; conformance treats it as failure.

### 4.4 Ports, factories and entry validators

```ts
export interface FileSystem {
  readFile(path: Path): Promise<Uint8Array>;
  writeFile(path: Path, data: Uint8Array): Promise<void>;
  readDir(path: Path): Promise<readonly Name[]>;
  stat(path: Path): Promise<Stat>;
  makeDir(path: Path): Promise<void>;
  remove(path: Path): Promise<void>;
}
export interface FileSystemFactory { create(limits: Limits): FileSystem; }
```

Each member's doc comment states its promises and, explicitly, what is UNSPECIFIED. Interfaces are
erased at runtime, so a JavaScript caller or JSON-parsed data can hand an implementation anything.
Each operation therefore gets a generated **entry validator**, `enter.readFile(path)`, which runs
every parameter guard and throws `INVALID_ARGUMENT`. The stub calls it first in every method
(§6.1), and conformance passes unbranded values to check it (§5.6). This is TypeScript's form of
"unknown becomes a runtime check".

The package contains no class implementing a port, no default backend, no factory instance, no
host API, no `export *` and no `any` in a public signature.

## 5. The generated `*-test-kit`

### 5.1 Layout

The same generated files as §4.1, with `src/` split into `doubles/` (stub, spy, mock, hostile,
fake), `shatter/` (seeds, schedules, dimensions, virtual time), `vectors/` (examples, hostile,
fuzz), `conformance/` (the suite, and comparison modulo unspecified dimensions) and the shim. The
entry exports `shatterSuite` (which returns `shatterTest`), the vectors, `registerConformance` and
`shimSuite`. It does **not** export the doubles.
`tests/self-check.test.ts` checks the kit itself (§5.7). `fixtures/negative/` holds sabotaged and
weakened doubles, never exported or published. Runtime dependencies are `filesystem-contracts` and
`test-bootstrap` (PRNG, shrinking, the VER05 property engine). No host API, clock or timer is used
(rule 17).

### 5.2 Kinds of double

Consumers reach doubles only through the `kit` that `shatterTest` passes in, so the kit controls
seeds and schedules. A double built any other way is a lint error (§7.4).

```ts
import seed from "../.ver37/seed.json" with { type: "json" };   // §5.4
const shatterTest = shatterSuite({ seed, macrotask: () => new Promise<void>((r) => setImmediate(r)) });

shatterTest("indexes every note", async (kit) => {
  const fs = kit.fake();
  await fs.makeDir(kit.path("/notes"));
  await fs.writeFile(kit.path("/notes/b.md"), kit.bytes("# B"));
  await fs.writeFile(kit.path("/notes/a.md"), kit.bytes("# A"));
  assert.deepEqual(await buildIndex(fs, kit.path("/notes")), ["A", "B"]);
});
```

| Double | Behaviour | Generated from |
|---|---|---|
| **Fake** | behaves as the `state` model says; shatters everything the model leaves open. A contract without a model has no fake. | `state` |
| **Stub** | scripted results, each checked for **legality** when scripted (type, refinements, a listed code); open dimensions of scripted results are still shattered | types, `errors` |
| **Spy** | wraps another double; records calls, frozen copies of arguments, and counts | ports |
| **Mock** | a stub with expectations about the *consumer's* calls, which may include their order | ports |
| **Hostile double** | unscripted, contract-legal adversarial results: boundaries, every listed code in turn, maximal shattering | refinements, `errors`, promises |

Every double runs the generated `enter.*` guards on the arguments it receives, so a consumer that
passes an unbranded or illegal value fails in its own tests.

### 5.3 The shattering table

For each dimension, the promise forms (sketch) and what the doubles vary when the contract leaves
it UNSPECIFIED. A promised dimension is honoured exactly and never varied. **Mandatory** schedules
run on every test that touches the dimension, before any random one.

| Dimension | Promise forms | Mandatory schedules when unpromised | Further random variation |
|---|---|---|---|
| Collection order | `order: ordered_by <key>`, `insertion`, `stable` | as the model yields, reversed, rotated by one, sorted descending, sorted by a wrong key | permutations |
| Async timing | `timing: completes_in_call_order`, `resolves_before_next_call` | settle in call order; in reverse call order; only after a macrotask | microtask and macrotask turns per settlement |
| Concurrency | `concurrency: linearizable`, `serialised`, `single_caller` | **latest-invoked linearises first**; earliest first | other orders; interleaved internal steps, so partial states are visible |
| Result aliasing | `result: fresh`, `shared_readonly` | an earlier result is overwritten by a later call | which buffer is reused |
| Byte-result shape | none | non-zero `byteOffset`; backing buffer longer than the view; a `Uint8Array` subclass | offsets and lengths |
| Input aliasing | `input <p>: copied_at_call`, `borrowed_until_settled` | the double reads the input after settling | read point |
| Choice among errors | `errors: first_in_listed_order` | each applicable `rejects` code in turn (W3707) | mixtures across calls |
| Error text | none, ever | random `message` and `stack`; only `code` and declared fields are stable | |
| Values in a refinement | a `state` model, `ensures` or `example` pins them | unpinned values at min, max, min + 1, max − 1; shortest, longest, multi-byte and combining text where allowed | other values |
| Partial work | `partial: all_or_nothing`, `prefix` | a failing write leaves nothing; everything; the longest proper prefix | other legal states |
| Floats | `tolerance: exact`, `within <abs> <rel>` (required) | both ends of the tolerance | within it |
| Determinism | `deterministic` (equal calls on equal abstract states agree) | two equal calls differ where the model allows | |
| Extra fields | `extensibility: closed` | one extra string- and one symbol-keyed property | names from the seed |
| `toString`, `toJSON`, inspection | `display`, with vectors | `toString`, `toJSON`, `Symbol.toPrimitive`, `util.inspect.custom` return random text | |
| Identity | `result: fresh` / `shared_readonly` | equal results are distinct objects; calls never share an object unless promised | |

**Virtual time.** The kit owns a seeded queue of pending settlements, drained in the schedule's
order through `queueMicrotask` chains and through the injected `macrotask` yield (rule 17: the kit
touches no host timer), so a consumer that assumes "done after one macrotask" fails. There is no
real delay. Settlements still pending when the body returns are `VER37_UNSETTLED` (a forgotten
`await`).

### 5.4 Seeds, replay and shrinking

A **seed artifact** works on today's build tool. A step in the package's `BUILD`
(`ver37-seed`, a program `test-bootstrap` ships beside its CLI) writes the untracked `.ver37/seed.json`:
`{"schema":"ver37.seed/1","inputs":"<sha256>","date":null}`, where `inputs` digests the sorted
`(path, sha256)` of the package's `src/`, `tests/` and the built `dist/` of its direct contract and
test-kit dependencies. The test imports it (§5.2), so it is an ordinary input. Under Kiln, the step
is an action and the file its output; `date` comes from a separate keyed input that only the daily
run sets (KILN00 §10.5), so pull-request keys never depend on the clock.

Every test runs, for each open dimension it touched on its first run, every mandatory schedule under
a **fixed mandatory seed set**, seeds 0 to 7 derived from the test name alone, then K
input-derived random seeds (3 in pull requests, 32 daily). A test touching no open dimension runs
once. **No grinding:** editing a comment can change the random seeds but not the mandatory set;
the gate refuses a result whose seed artifact differs from the recomputed one; replay overrides
work only locally; and there are no retries. The run multiplier is unmeasured; slice T4 measures
it.

**Replay and shrinking:** a failure prints seed, dimension, schedule and a one-line replay command;
values shrink with `test-bootstrap`'s shrinkers (VER05), and schedules towards the smallest
permutation and fewest turns that still fail. A seed-dependent failure is a reliance bug in the
caller, never "flaky"; one found by the daily run is filed against the caller.

### 5.5 Hostile and fuzz vectors

These are *inputs* for implementations, derived from types and refinements. For `Int lo hi`:
`lo`, `lo + 1`, `hi − 1`, and just outside, `lo − 1` and `hi`, plus `NaN`, `-0`, `2^53` and
non-numbers. For text: empty, maximum UTF-8 length and one more, NUL, lone surrogates, NFC/NFD
pairs, `/`, `.`, `..`. For `Bytes`: empty, one byte, the limit and one more, shared and detached
buffers. For records: each field at each boundary, missing fields, extra fields and polluted
prototypes. For ports: random call sequences from the `state` alphabet (VER04m §6.2), with capped
lengths. For every parameter: unbranded values smuggled with `as never` inside the kit, the only
non-contracts code allowed to do so. Fuzz vectors come from the same generators, under
`test-bootstrap`'s property engine with a fixed budget.

### 5.6 The conformance suite

An implementation registers its factory once, in its `tests/conformance.test.ts`:
`registerConformance(() => createMemoryFileSystemFactory())`. The suite contains:

1. every `example` and vector as unit tests, and every `claim` as a property (VER04f);
2. **protocol traces**: random call sequences against the implementation and the model, compared
   **modulo unspecified dimensions** (an unordered list as a multiset, an error as one of the
   applicable codes);
3. refinement rejection: every just-outside and unbranded vector is refused with
   `INVALID_ARGUMENT`, before any state changes;
4. error legality: every thrown value is this contract's `ContractError` with a listed code;
5. **no input in errors** (CWE-209): inputs carry a unique canary that must not appear in any
   error's message, fields or stack;
6. promises: `fresh` (mutate a result, check the next one), `copied_at_call` (mutate the input
   after the call), `all_or_nothing` (fail a write, check the old state), `linearizable`
   (concurrent traces have a valid linearisation under the model);
7. factory promises: two `create` calls give independent, empty file systems.

### 5.7 Doubles must pass conformance

The kit's self-check runs the conformance suite against the fake and the hostile double over many
seeds; a double that breaks a promise is `VER37_DOUBLE_NONCONFORMANT`. Passing conformance is not
enough, since a double that varies nothing also passes. So the self-check also measures **shatter
coverage**: across seeds, every UNSPECIFIED dimension must take at least two observably different
values (two orders, two settlement orders, two error choices), or it is `VER37_SHATTER_COVERAGE`.
The negative controls in `fixtures/negative/` must fail: a double breaking `fresh` and one
returning an unlisted code fail conformance; one with order shattering off fails shatter coverage.

### 5.8 The composer's shatter shim

`shimSuite` returns a `shimTest` whose `shim(realFactory)` wraps a real implementation in a
composer's **tests**. The body runs once per **mandatory schedule**, and its assertions must hold in
every one: results as returned, reversed, rotated and sorted descending; settlement in call order
and in reverse; concurrent calls forwarded latest first; byte results at a non-zero offset in a
larger buffer; extra fields and replaced error text. So a real implementation that happens to
return sorted names, or whose order one reversal happens to sort, cannot hide a reliance.

The shim **cannot** vary what it has no model for: which error is chosen, unpinned values, partial
work, or the implementation's handling of input buffers. Those are shattered only by doubles.
Importing the shim, or anything else from a test kit, from `src/` is
`VER37_SHIM_IN_SHIPPING_CODE`.

## 6. The `*-implementation` package: the opt-in stub and ownership

### 6.1 The opt-in stub

A stub exists only when someone asks for one, naming the language:

```sh
warrant generate filesystem.warrant --scaffold-implementation typescript --variant memory
```

It is **one-shot**. It refuses an existing directory (`VER37_SCAFFOLD_OVERWRITE`), whatever other
flag is passed; after creating `filesystem-memory-implementation/`, no Warrant command writes there
again. Ordinary generation has no create-if-missing step, and an author may equally write the
package by hand.

The stub's `package.json` has a runtime edge to `filesystem-contracts`, a dev edge to
`filesystem-test-kit`, one `exports` entry, `main` at `dist` and
`files: ["dist","src","tests","tsconfig.json","README.md","required_capabilities.json"]`; its
`tsconfig.json` is self-contained. `src/index.ts` exports **only the factory**, typed as the
factory interface from `filesystem-contracts` (D17). Behind it is **one class per port**,
unexported, each implementing exactly one interface:

```ts
class MemoryFileSystem implements FileSystem {
  readonly #limits: Limits;
  constructor(limits: Limits) { this.#limits = limits; }
  async readFile(path: Path): Promise<Uint8Array> { enter.readFile(path); throw unimplemented(); }
  // ... every other operation the same way: guard first (types are erased), then UNIMPLEMENTED
}
class MemoryFactory implements FileSystemFactory {
  create(limits: Limits): FileSystem { enter.create(limits); return new MemoryFileSystem(limits); }
}
export function createMemoryFileSystemFactory(): FileSystemFactory { return new MemoryFactory(); }
```

It also writes `tests/conformance.test.ts` (§5.6), `BUILD`, `BUILD_windows`, `README.md`,
`CHANGELOG.d/` with a first `@actions:` shard, and a `required_capabilities.json` that grants
nothing. The stub compiles, and its conformance fails on every operation, on purpose. The gate has
no "scaffold" exemption, so it cannot merge until it passes.

### 6.2 Ownership, and when the contract changes

The package belongs to its author (D8). They add private modules, internal tests, data
structures, and edges to other contracts whose objects they receive by injection. Nothing
regenerates it. It stays small: one contract, one class per port.

| Contract change | What the author sees |
|---|---|
| New operation, or new member of a record it builds | `tsc` fails: the class no longer satisfies its interface |
| New error code or new promise | `tsc` passes; conformance fails on the new promise or the new code's vectors |
| Weakening: a promise removed, a code removed or renumbered, a refinement widened | needs VER29 §5.3.1's `Contract-Change-Accepted` trailer; consumers that relied on the old promise now fail against doubles that shatter it |
| Doc comment only | nothing: the contracts' built surface is byte-identical (§8.3) |

`warrant contract-sync <dir>` only reports missing methods, new codes and new promises.

## 7. Enforcement

### 7.1 Where each check runs

Kiln core knows none of this (D9). Each check is a plugin or language-pack step producing neutral
data or evidence.

| Check | Runs as | Language-aware? |
|---|---|---|
| Edge rules R1–R6 and R9's edges, justifications, imports against edges | `contracts-policy` plugin on `verify`, reading `kiln.deps/1`, `kiln.imports/1`, package ids and name suffixes; its evidence is required by the `gate` policy | No |
| R7 | Warrant checker | Warrant only |
| R8, R9's wiring rule | TypeScript type-aware lints | Yes |
| `package.json` → `kiln.deps/1` | the npm language pack, `dependencies` hook | Yes |
| Sources → `kiln.imports/1`, and the syntactic lints | TypeScript pack, one parse (§7.3) | Yes |
| Type-aware lints and `tsc --noEmit` | TypeScript pack, an `exec` step running `tsc` | Yes |
| Drift (§3.8), extractability (§7.6) | `exec` steps added by `contracts-policy`, argv from the pack | Only the argv |
| Hyrum diagnosis (§8.6) | `hyrum-diagnosis`, an `observe` step on `run:done` | No |

KILN17 makes `gate` core-owned with exactly one answer, so the policy plugin cannot tap it. It
taps `verify` and emits `kiln.evidence/1`, and the protected gate policy (KILN17 §4.2, KILN18
§5.2) names it as the producer that must satisfy the `contracts-policy` claim. That is the
verify-and-gate placement D9 asks for.

### 7.2 The edge rule, justifications and the `kiln.deps/1` amendment

npm has no place for metadata on a dependency, so justifications live in one top-level object of
the composer's `package.json`, keyed by dependency name (the issue number is illustrative):

```json
"dependencyJustifications": {
  "@coding-adventures/filesystem-memory-implementation": {
    "reason": "note-index-composition is the composition root; it picks the in-memory file system so the web build needs no host file access.",
    "issue": 12345
  }
}
```

The npm language pack copies each one onto its edge. A justification with no matching dependency,
or on an edge that needs none, is `VER37_STALE_JUSTIFICATION`, so they cannot rot.

**Edges follow the target, not the name.** The pack resolves each `file:` specifier to the package
it points at, so an alias (`"fs": "file:../filesystem-memory-implementation"`) is an edge to that
implementation, and `optionalDependencies` and `peerDependencies` are edges too. In a
contract-using package an internal dependency by any other specifier (`npm:`, a version range,
`link:`) is `VER37_FORBIDDEN_EDGE`. So is an implementation edge outside `dependencies` and
`devDependencies`, the only fields today's build tool selects on.

**Proposed KILN17 amendment.** KILN17 is not edited here; the owner accepts these as a unit.

| # | Amendment |
|---|---|
| A1 | **`kiln.deps/1` is defined** as canonical JSON: `{"schema":"kiln.deps/1","package":"<id>","edges":[{"to":"<id>","kind":"runtime"\|"dev"\|"peer"\|"optional"\|"build","class":"package"\|"toolchain"\|"test-support","origin":"<text>","justification":{"reason":"<text>","issue":<n>}}]}`. A program's id carries `programs/`, as the build tool's does. `class` is the pack's neutral fact: `toolchain` for an external build or type dependency, `test-support` for the test infrastructure the pack names in its own identity (`test-bootstrap` for npm), else `package`. Edges are unique and sorted by `(to, kind)`. `origin` is at most 128 bytes of pack text for diagnostics (`package.json#dependencies`). `justification` is optional; `reason` is 16 to 512 bytes of UTF-8 without control characters; `issue` is an integer from 1 to 2³¹−1. The core uses edges as graph edges and passes justifications to plugins **without interpreting them**. |
| A2 | **`kiln.imports/1` is new:** `{"schema":"kiln.imports/1","package":"<id>","files":[{"path":"<rel>","imports":[{"to":"<id>"\|null,"subpath":"<text>","form":"static"\|"type"\|"dynamic"\|"require"\|"reexport","resolved":"in-package"\|"package"\|"builtin"\|"escape"\|"refused"}]}],"unscanned":["<rel>"]}`, files sorted by path. A language pack produces it. |
| A3 | **A built-in `actions` step on `declare`**: a language-neutral, core-owned `derive` step, like `rule-expand`, that expands `@actions:` keys from the replayed log over the tracked file listing (§8.2). |
| A4 | **`changelog-log` admits the `@actions:` namespace**, through the reserved-`@` mechanism of build-tool-package-inputs.md §4.1, which already proposes the KILN07 key-namespace amendment. No further KILN07 change. |

**The check.** For each package the plugin computes the closure (§2.2) and applies R1–R6 and R9:
`VER37_FORBIDDEN_EDGE` for R1–R4 (never overridable), `VER37_UNJUSTIFIED_IMPLEMENTATION_EDGE` for
R5, `VER37_NOT_A_COMPOSER` for R6, `VER37_COMPOSER_WITHOUT_DOUBLES` for R9 and
`VER37_MALFORMED_JUSTIFICATION`.

### 7.3 The TypeScript import scan

A package is **contract-using** if it has a role suffix or an edge to a package that does. The scan
covers every file in it, tests included, and parses `.ts`, `.mts`, `.js` and `.mjs` with the repo's
Go TypeScript parser (`code/packages/go/typescript-parser`, grammar `ts5.8`). It records import
declarations, `export ... from`, `import()`, `require()`, triple-slash references and
`import type`.

- **Any other file fails** (`VER37_UNSCANNED_FILE`) unless its extension is on a closed non-code
  list (`.json`, `.md`, `.txt`, `.warrant`, data fixtures) or it is `BUILD*`. So `.cts`, `.cjs`,
  `.tsx`, `.jsx`, `.node`, `.wasm` and anything unknown fail until the scan covers them. So does a
  file the parser rejects. The `ts5.8` grammar has known gaps (its README;
  `ts58_grammar_gaps_test.go`); pilot files must parse, and gaps found are fixed in the grammar.
- **Only three specifier forms are allowed:** `node:<builtin>`; the bare name of a declared edge,
  with no subpath; and a `./` or `../` path that stays inside the package root and never enters
  `node_modules`. Everything else is refused: an undeclared name (`VER37_UNDECLARED_IMPORT`), a
  subpath (`VER37_DEEP_IMPORT`), a non-literal specifier or `createRequire`
  (`VER37_UNSCANNABLE_IMPORT`), a path leaving the package (`VER37_IMPORT_ESCAPES_PACKAGE`), and
  absolute paths, `file:`, `data:` and other URLs, `#` imports and query suffixes
  (`VER37_REFUSED_SPECIFIER`).
- **Repo-wide:** in *every* TypeScript package, contract-using or not, a path specifier that
  resolves, or enters through `node_modules`, into a `*-implementation` directory is refused. Today
  6 directories under `code/packages/typescript` and 12 under `code/programs/typescript` import
  across their package root (`perceptron` and `script-ductus` among them). None targets a
  `*-implementation`, of which there are none, so the rule starts at zero and needs no baseline.
- **Purity is unmeasured.** KILN17 §7.3 requires `derive` steps to pass its purity check, and
  whether `go/typescript-parser` and its dependencies do is unknown. Slice K3 measures it. If they
  fail, the scan runs as an `exec` step using the same parser as a tool: its output is not memoised
  across runs, which costs time, not soundness.

### 7.4 Lints

The **syntactic tier** runs on the scan's parse. The **type-aware tier** runs `tsc` over the
package's program as an `exec` step. Tests run with `--experimental-transform-types`, which strips
types unchecked (VER36 round 6, M-15b), so `tsc --noEmit` over `src/` **and** `tests/` is a
mandatory action in every contract-using package.

| Code | Tier | Refuses, in consumers, implementations and composers |
|---|---|---|
| `VER37_CAST` | syntactic | `as unknown as T`, `as any`, `<T>expr`, `as never` outside generated code, any `as` to a contract brand or port |
| `VER37_ANY_FLOW` | type-aware | a value typed `any` (`JSON.parse`, untyped externals) assigned, passed or returned where a contract type is expected |
| `VER37_USER_GUARD` | type-aware | a hand-written type guard (`x is T`) or assertion signature (`asserts x is T`) whose `T` is a contract type |
| `VER37_SUPPRESSION` | syntactic | `@ts-ignore`, `@ts-expect-error`, `@ts-nocheck`, and disable comments naming these rules |
| `VER37_DOWNCAST` | type-aware | narrowing a contract port or record to a non-contract type, by `as`, a type guard or `instanceof`; in a composer, any cast to an implementation's type |
| `VER37_ERROR_TEXT_READ` | type-aware | where `e` may be a `ContractError`: `.message`, `.stack`, `e["message"]`, destructuring them, `String(e)`, `` `${e}` ``, `e.toString()`, `JSON.stringify(e)`, `util.format` or `util.inspect`; `assert.throws` or `assert.rejects` with a regular expression or object matching text; matching or splitting such text |
| `VER37_REFLECTION` | type-aware | on a contract record, port or error: `Object.keys`, `values`, `entries`, `assign`, `getOwnPropertyNames`, `getPrototypeOf`, `Reflect.ownKeys`, `for…in`, object spread or rest, `.constructor`, `JSON.stringify`, `structuredClone` (arrays and bytes may be iterated) |
| `VER37_LEAKED_IMPLEMENTATION` | type-aware | R8: an exported value or type of a composer library that comes from an implementation; R9: an implementation factory called outside the wiring module |
| `VER37_HAND_ROLLED_DOUBLE` | type-aware | in a consumer or composer test, a value typed as a contract port that does not come from the `shatterTest` kit (object literal, class or `Proxy`); hand-written fakes do not shatter. **Gates from phase 1** in any package absent at the merge base |
| `VER37_SHIM_IN_SHIPPING_CODE` | syntactic | an import of the test kit from `src/` |
| `VER37_BUILD_SMUGGLE` | syntactic, over `BUILD*` | `--prefix ../<pkg>` chain-installs of packages outside the closure; chain-installs are install mechanics, not edges (VER36 round 6, M-15c), so they may install only what `package.json` declares |
| `VER37_GLOBAL_STASH` | syntactic | writes to `globalThis`, `Symbol.for` and `process.binding`: side channels between implementations and consumers |

The syntactic tier over-approximates (it may flag `.message` on a non-contract error). Where the
type-aware tier runs, it is authoritative and clears those findings.

### 7.5 SRP and a closed surface

- A class's `implements` clause plus everything it inherits names **at most one** contract port, in
  implementations **and composers**. The same holds for an object literal returned by a factory
  function. TypeScript is structural, so the type-aware tier also refuses one instance flowing into
  two different port types (`VER37_MULTIPLE_INTERFACES`). Helpers stay unexported.
- One package per implementation of a contract, with one class per port (D17).
- An implementation package's entry exports **only the factory**: for each factory port of its
  contract, one function whose declared return type is that interface (`VER37_EXPORT_SURFACE`). A
  composer therefore has no concrete type to keep or cast to.
- A class or literal implementing a port has **no public member the interface lacks**
  (`VER37_EXTRA_MEMBER`); private state uses `#` fields.

### 7.6 The extractability check

D6's "hand it to someone", run mechanically by an `exec` step **inside KILN05 isolation**, with no
checkout, siblings or network. The recipe:

1. For each package in the implementation's closure, stage its published surface (§8.3): `dist/`
   and the normalised manifest with its dependency fields removed. Run `npm pack --ignore-scripts`.
2. Run `npm pack --ignore-scripts` on the implementation itself (its `files`, §6.1).
3. Unpack the implementation into `work/impl/` and remove its `dependencies` and `devDependencies`.
   Its repo lockfile records `file:../x` paths, so it is not used.
4. In `work/`, run `npm install --offline --ignore-scripts --no-package-lock` on the dependency
   tarballs and the **toolchain tarballs** (`typescript`, `@types/node` and their dependencies).
   Those are provisioned by the `toolchain` step, pinned by sha512 in a data file of the emitter
   package. The flat `work/node_modules` is what `impl/` resolves.
5. In `work/impl/`, run `tsc` with the package's own `tsconfig.json`, then conformance.

Failure is `VER37_NOT_EXTRACTABLE`. A pass is evidence that the package is small and
self-contained, not a security claim. The recipe is a design: slice K6 proves it.

Every `VER37_*` code fails the gate, except those §10 phases in later; W3706 is only a warning.
Messages name the rule, the file and the package, and quote no source beyond the specifier.

## 8. How Kiln decides what to rebuild

### 8.1 Package level works today

The structural property needs no new Kiln feature. The Go build tool builds its graph from direct
`dependencies` and `devDependencies` `file:` edges in `package.json`
(`internal/resolver/resolver.go`). A consumer has no edge to an implementation, so `affected_nodes`
from a change to `filesystem-memory-implementation` reaches only it and its dependents, which are
composers. So A1 and A2 (§9.2) run on today's build tool at package level; per-action
granularity needs Kiln.

### 8.2 Per-action declarations from the change log

Each package's `CHANGELOG.d/` holds `kiln-change/1` shards (KILN07; build-tool-package-inputs.md
§4.1). A4 adds the `@actions:` namespace, with the same per-key chains, `null` tombstones and
KILN12 compaction, unchanged.

| Key | Value | Meaning |
|---|---|---|
| `@actions:action:<name>` | `{rule, inputs, uses, outputs, why}` | One action. `rule` names a pack rule that supplies argv; `inputs` and `outputs` are package-relative patterns, and an input beginning `//` is repository-relative (config or sources outside the package); `uses` lists `{package, artifact}` (§8.3), `.` being this package. |
| `@actions:each:<name>` | `{rule, over, inputs, uses, outputs, why}` | One action **per tracked file** matching `over`; `{match}`, `{dir}`, `{stem}` and `{name}` in `inputs` and `outputs` are filled per match; actions are named `<name>/<match>`. |
| `@actions:publish:<artifact>` | `{from, outputs}` | An artifact other packages may `use`, such as `surface`; anything unpublished is private. |

The present set of actions is the replay of the log expanded over the tracked file listing (D11),
never a list. Adding a blog article adds a file, and `@actions:each` gives it its own action with
no shard change; two PRs adding actions write two shards, and disjoint keys commute (KILN07). A
package with no `@actions:` keys is one action whose inputs are its `@inputs:` declaration, as
today, so adoption is per package. KILN17 §5's caps on `map` width and fragment size apply, and an
`each` pattern matching nothing is an error (build-tool-package-inputs.md §5.4).

The generated contracts package declares (one line per change, abridged):

```json
{"key":"@actions:action:build","previous":[],"value":{"rule":"ts-build","inputs":["src/**/*.ts","tsconfig.json","package.json"],"uses":[],"outputs":["dist/**"],"why":"Compile the contract to its public surface."}}
{"key":"@actions:publish:surface","previous":[],"value":{"from":"build","outputs":["dist/**/*.js","dist/**/*.d.ts","package.json"]}}
{"key":"@actions:action:drift","previous":[],"value":{"rule":"warrant-drift","inputs":["**","//code/specs/contracts/filesystem/**"],"uses":[{"package":"typescript/warrant-emitter","artifact":"tool"}],"outputs":[],"why":"Regenerate from the canonical contract with this generator and compare."}}
{"key":"@actions:each:test","previous":[],"value":{"rule":"ts-node-test","over":"tests/*.test.ts","inputs":["{match}","tsconfig.test.json"],"uses":[{"package":".","artifact":"surface"},{"package":"typescript/test-bootstrap","artifact":"surface"}],"outputs":[],"why":"One action per test file, against the built surface."}}
```

The sources a drift action reads outside its package are declared there, never with a row in the
build tool's hard-coded registries. Generated tests import `dist/`, so an edit that leaves `dist/`
unchanged does not re-run them. A consumer or composer package adds an `@actions:action:seed` whose
output, `.ver37/seed.json`, is an input of its test actions (§5.4).

### 8.3 Keys from output digests

A consumer's action is keyed on the **digests of the artifacts it uses** (KILN17 §8.2), not on the
keys of the actions that produced them.

- The contracts' `surface` is `dist/` plus a **normalised manifest**: `package.json` reduced to
  what resolution and loading read (`name`, `type`, `main`, `types`, `exports`, `sideEffects`,
  `dependencies`, `peerDependencies`), in canonical bytes. Node must read a `package.json` to
  resolve the package; isolated consumers are given this one, so their reads stay inside the
  artifact. Provenance is in `warrant.lock.json`, outside it.
- It is built without comments, source maps or declaration maps (§4.1). A doc-only edit to the
  `.warrant` regenerates `src/`, `contract.warrant` and the lock, and re-runs `build` and `drift`,
  but the surface bytes are identical, so nothing downstream runs, the contracts' own tests
  included. The price is that editors lose JSDoc from the `.d.ts`; the README and
  `contract.warrant` carry the documentation.
- An implementation publishes its own `surface`, which only composers use.
- A consumer's `build` uses only the contracts' `surface`; its test actions also use the test kit's.
  A change to the doubles alone re-runs consumers' tests and implementations' conformance, but not
  consumers' builds.

### 8.4 Traced reads verify the declarations

Each action runs with KILN04 read tracing. Every observed read must match the action's `inputs`,
the files of the artifacts it `uses`, or its toolchain closure. Anything else is
`VER37_UNDECLARED_READ`: an **error**, not a cache miss (D11). A write outside `outputs` is
`VER37_UNDECLARED_WRITE`. A declared input never read is a warning, since over-declaring costs
rebuilds, not soundness. Narrow keys are used only for actions that are **both** verified and
isolated. Where the tracer is not qualified for a host (KILN04 §13), or the action runs without
qualified KILN05 isolation, it is keyed as KILN17 §8.2 keys legacy `exec` work: on the whole
package **and its whole closure's sources**, with no reliance on published artifacts. A declaration
nobody has checked therefore never narrows a key. This reuses KILN04's recording and manifests
without editing KILN04; what is new is the policy turning a mismatch into a failure.

### 8.5 What rebuilds, by change

The per-action rows assume verified, isolated actions (§8.4).

| Change | Actions that run | Actions that do not |
|---|---|---|
| Internals of `filesystem-memory-implementation` | its build, unit tests, conformance, extractability; the composer's build and tests | all of contracts, test kit and `note-index` |
| `.warrant`: a new operation | contracts and test kit; every implementation's build (fails `tsc` until the method exists) and conformance; consumers; composers | none downstream |
| `.warrant`: doc comment only | contracts' and test kit's `drift` and `build` | everything else: surfaces are identical |
| Generator change to doubles only | every generated package's drift; test kit `build`; consumers' test actions; implementations' conformance and extractability; composers' tests | consumers', implementations' and composers' builds |
| One test file in `note-index` | that file's test action (and `seed`) | the build and other test files |
| One blog article (second pilot) | that article's render action | other articles, unless a shared input's digest changed |

### 8.6 The Hyrum diagnosis

`hyrum-diagnosis` is an `observe` step on `run:done` (KILN17 §3). It reads the redacted event
snapshot (which actions ran, with package, role, kind and result) and **structured evidence**: each
test action emits `ver37.failure/1` records from the kit's reporter (test, seed, dimension,
schedule, and stack frames reduced to `{package, file}`), and each conformance action its verdict
with the test-kit digest it ran against. It parses no log text, writes a report, and never passes
or fails the run: the failure has already failed it.

| # | Observation | Verdict |
|---|---|---|
| H1 | A composer test fails, and an implementation in its closure fails conformance at this head | `implementation-fault: <implementation>` |
| H2 | A composer test fails, and every implementation in its closure passed conformance at this head, against the test kit digest in the closure | `composer-bug-or-caller-reliance`; candidates are the composer itself and the closure's consumers of the involved contracts, ranked by appearance in the failure record's frames |
| H3 | A consumer test fails under some seeds and passes under others | `caller-reliance (seed-dependent)`, with the replay command |
| H4 | A test kit self-check fails | `test-kit-fault`; verdicts depending on that kit become `undiagnosed` |
| H5 | Conformance evidence is missing, stale or unverified for an implementation in the closure | `undiagnosed`; the diagnosis never guesses |

H2 is the owner's rule. If a caller relied on unpromised behaviour, fix that caller, by removing
the reliance or by adding a promise (a contract change, so everyone rebuilds: the honest price). The
evidence cannot tell that apart from an ordinary bug in the composer's own wiring, so the verdict
says both. Rarely the cause is a conformance suite too weak to catch a broken promise (§12); the
fix is then a new vector.

### 8.7 No cutoff

Nothing here skips a consumer whose inputs changed (D10). A consumer has no edge to any
implementation, so propagation stops at composers by ordinary keying. The only early stop is
§8.3's byte-identical surface, which KILN17 §8.2 already allows. KILN17's `cutoff` hook stays
reserved and disabled.

## 9. Worked example: an in-memory file system

### 9.1 The packages

| Package | Role | What it is |
|---|---|---|
| `filesystem-contracts` | contracts | generated from §3.2, in `code/packages/typescript/` |
| `filesystem-test-kit` | test kit | generated, beside it |
| `filesystem-memory-implementation` | implementation | stub requested once (§6.1), then written; stores nodes in a `Map`, so `readDir` naturally returns insertion order, which the contract does not promise |
| `note-index` | consumer | `buildIndex(fs: FileSystem, dir: Path): Promise<readonly string[]>`: the titles of the `.md` files in `dir`, sorted by title |
| `note-index-composition` | composer (`*-composition`), in `code/packages/typescript/` | calls `createMemoryFileSystemFactory()`, seeds notes, calls `buildIndex` |

The existing `typescript/file-system` package, one VFS class with an inode table, is not touched;
its migration is a later candidate (§10). The correct consumer sorts its own output, so neither
`readDir` order nor settlement order matters, and `Promise.all` keeps positions:

```ts
export async function buildIndex(fs: FileSystem, dir: Path): Promise<readonly string[]> {
  const names = (await fs.readDir(dir)).filter((n) => n.endsWith(".md"));
  const titles = await Promise.all(names.map(async (n) => titleOf(await fs.readFile(join(dir, n)))));
  return [...titles].sort();
}
```

### 9.2 Acceptance demonstrations

Each demonstration has negative controls, so it cannot pass vacuously.

**A1. An implementation-only change rebuilds only that implementation and its composers.**
Replace the memory implementation's `Map` with a sorted trie; the contract is unchanged. The
rebuild set must be exactly `filesystem-memory-implementation` (build, unit tests, conformance,
extractability) and `note-index-composition` (build, tests). No action of `filesystem-contracts`,
`filesystem-test-kit` or `note-index` runs. This holds at package level on today's build tool and
at action level under Kiln. *Negative controls:* add
`import "../filesystem-memory-implementation/src/trie.ts"` to `note-index`, which must give
`VER37_IMPORT_ESCAPES_PACKAGE`; add the implementation as an unjustified `devDependency` of
`note-index`, which must give `VER37_UNJUSTIFIED_IMPLEMENTATION_EDGE`.

**A2. A contract change rebuilds all implementations and consumers.** Add
`op rename(from: Path, to: Path)` to `FileSystem` and regenerate. Both generated packages change
and their drift checks pass. The memory implementation fails `tsc` ("missing `rename`") until its
author adds the method, then must pass the new conformance traces. `note-index` and
`note-index-composition` rebuild. Then edit only a doc comment in the `.warrant`: under Kiln, the contracts'
and test kit's `drift` and `build` actions run, surface digests are unchanged, and **nothing else runs**.
Today's package-level build tool still rebuilds dependents; the difference is §8.3's measured
benefit. *Negative control:* hand-edit `filesystem-contracts/src/ports.ts` without changing the
`.warrant`; the check must give `VER37_GENERATED_DRIFT`.

**A3. A planted ordering or timing assumption in a consumer fails against the shattering
doubles.** Plant an ordering reliance: delete the `.sort()`, so titles follow `readDir` order. The
§5.2 test writes `b.md` then `a.md` and expects `["A", "B"]`. It must fail under a mandatory
schedule ("as the model yields", which gives insertion order, or "sorted by a wrong key"), with
certainty rather than by luck, printing the seed, the dimension (`readDir.order`), the schedule and
a replay command that reproduces it. Plant a timing reliance in a separate test: start a
`writeFile` of a new cache entry without awaiting it, then `readFile` the entry. The contract
promises `linearizable`, not call order, so the mandatory **latest-invoked linearises first**
schedule runs the read before the write and it rejects with `NOT_FOUND`, every time. *Negative
control:* the correct consumer of §9.1 passes every mandatory schedule and 32 random seeds, so the
failures come from the plants, not noise.

**A4. A slipped-through assumption is flagged at the composer.**

To simulate the slip, point A3's planted ordering consumer, through the acceptance harness only, at
a **weakened test kit** fixture from `filesystem-test-kit/fixtures/negative/` whose `readDir` order
shattering is off and whose names come back sorted; it stands for a generator bug. The consumer's
tests now pass: the reliance has slipped through. The composer's integration test (using the real
kit's shim) writes `b.md` then `a.md` into the real memory implementation and asserts
`["A", "B"]` under **every** mandatory shim schedule. Reversal happens to sort that result, but the
"as returned" schedule yields `["B", "A"]` and fails. The memory implementation passes conformance
at the same head, so the verdict is H2, `composer-bug-or-caller-reliance`, with `note-index` listed
first and `note-index-composition` second.

*Negative controls:* the weakened kit fails its own shatter-coverage self-check
(`VER37_SHATTER_COVERAGE`), so in the real repo the slip is also caught at the kit. A shim fixture
with only the "reversed" schedule lets the planted consumer pass, which proves the schedules
matter. A real bug planted in the memory implementation (`readFile` returns stale bytes after an
overwrite) fails conformance, and the composer failure is diagnosed H1, `implementation-fault`.

## 10. Ratchet and migration

- **New violations fail; existing ones are listed.** No package today has a `-contracts`,
  `-test-kit`, `-implementation` or `-composition` suffix, so the edge rules, and the repo-wide
  escape rule (§7.3), start with **zero** existing violations. The lints apply only to contract-using packages. A legacy package that adopts a
  contract may trip them on old code, such as syntactic `.message` reads on non-contract errors.
- **No baseline file.** A committed baseline would be a merge-conflict point, which D11 forbids.
  The gate instead also runs the lints at the merge base, as a cheap pure step memoised by bytes,
  and fails when any `(package, rule, file)` count at head exceeds the base count. Each run's
  report lists every existing site. A fix and a new violation in one file can cancel out; that
  weakness is accepted for the ratchet.
- **Phases.** In phase 1, edge rules, drift, the scan and (for new packages) the hand-rolled-double
  lint gate, while other lints and stale justifications report only. In phase 2, the lints gate on new sites. In phase 3, traced-read
  verification gates where the tracer is qualified.
- **Migrating existing code** is opt-in, one package at a time. `typescript/file-system` could
  split into a contract and an implementation. `typescript/logic-gates`'s 38 `throw` sites with
  input in the message (VER36 round 6, M-15a) become codes when it adopts a contract.
- **Hard-coded registries.** The build tool's `repository_inputs.go` holds static rows of the kind
  D11 rejects. New contract packages MUST NOT add rows there; they declare reads in their own log.
  Retiring the old rows is build-tool-package-inputs.md's work.
- **The blog is the second pilot** (D13), measured separately and in parallel. It uses
  `@actions:each` to give every article its own render action. Its measurements and design belong
  to its own spec.

## 11. Small slices, in order

Each slice lands with tests and at least one negative control. **OR** marks owner review.

| # | Slice | Acceptance | Negative control | OR |
|---|---|---|---|---|
| W1 | Extend `code/grammars/warrant/` to the contract surface: `port`, promise rows, refinements, numbered errors, factory ports, `record`, `variant`, `state`, `step`, `example`, `claim`; regenerate the Rust embedding | §3.2 and ten fixtures parse; `warrant-syntax-v1` and `warrant-layout-v1` unchanged | each malformed fixture refused | yes |
| W2 | Generate the TypeScript lexer and parser into `typescript/warrant-syntax`, with the hand-written admission layer (§3.7) | `--check` regeneration is clean; W1 fixtures parse | a hand-edited generated file fails `--check` | |
| W3 | Golden agreement; then retire the old parser in `warrant-compiler` | equal on every `warrant-layout-v1` case (Rust, Go) and syntax case (Rust); `warrant-compiler` tests pass on the new front end | a one-token-kind change in a test copy fails the comparison | |
| G0 | Interim drift sweep as a required CI step (§3.8) | runs on every PR; uses a stub generator until T1 | an edited `.warrant` with no regeneration fails the step | |
| T1 | Emitter: checker W3701–W3709 | one passing and one failing fixture per rule | each failing fixture yields exactly its code | |
| T2 | Emitter: contracts package and drift `--check` (§4, §3.8) | `filesystem-contracts` generated; `tsc`, tests and drift pass | hand edit gives `VER37_GENERATED_DRIFT`, also through G0 | |
| T3 | Test kit: stubs, spies, mocks, hostile double, seed artifact, schedules, §5.3 dimensions | a self-test per dimension | order-off fixture fails shatter coverage | |
| T4 | Hostile and fuzz vectors, conformance, doubles pass conformance, shim; **measure the run multiplier** | fake and hostile double pass over 256 seeds | `fresh`-breaking and unlisted-code fixtures fail | |
| T5 | Model-backed fake from `state` (VER04m mode P) | agrees with the model on 10,000 traces | a fake with one step changed fails | yes |
| T6 | `--scaffold-implementation typescript` and `contract-sync` | stub compiles; conformance fails with `UNIMPLEMENTED`; a run without the flag writes no implementation | second run gives `VER37_SCAFFOLD_OVERWRITE` | |
| P1 | The §9.1 packages, by hand on T1–T6 | all green on today's build tool | deleting `buildIndex`'s `.sort()` turns P1's tests red | |
| P2 | A1 and A2 rebuild sets at package level on today's build tool; ships without Kiln | selected sets match §8.5's package rows | adding the implementation as a `devDependency` of `note-index` puts `note-index` in A1's set, so the measurement can fail | |
| K1 | KILN17 A1–A2 accepted; the npm language pack emits `kiln.deps/1` | golden vectors for the pilot's `package.json` files | malformed and stale justifications refused; an aliased dependency resolves to its target | yes |
| K2 | `contracts-policy`: R1–R6, R9 and gate wiring | A1's second negative control fails | a justified edge in a package that is not a composer gives `VER37_NOT_A_COMPOSER` | |
| K3 | Import scan to `kiln.imports/1`; measure the parser against KILN17 §7.3 | every pilot file scanned; a vector per `form` | escape, deep, URL, `.cjs`, non-literal and unparseable each fail | |
| K4 | Syntactic lints | clean pilot | a fixture per code | |
| K5 | Type-aware lints (R8, §7.5); mandatory `tsc --noEmit` over tests | clean pilot | a fixture per code, including a structural two-port class | |
| K6 | Extractability | memory implementation passes in an isolated root | a fixture importing a sibling path fails | |
| K7 | KILN17 A3–A4: `@actions:` expansion and output-digest keys | §8.5's action rows on the pilot | a doc-only `.warrant` edit runs no consumer action | yes |
| K8 | Traced-read verification | pilot actions verified on Linux | a test reading an undeclared fixture gives `VER37_UNDECLARED_READ` | |
| K9 | `hyrum-diagnosis` | A3 and A4 verdicts as specified | A4's last negative control gives H1, not H2 | |
| P3 | §9.2 in full: A3, A4, and A1–A2 at action level | as specified | all §9.2 negative controls | yes |
| B1 | Blog pilot spec, from its measurement | owner review | — | yes |
| L-perl | our own typed Perl dialect (D20), after L-lua: grammar, checker, emitter, scan, lints | that lane's §9.2 | its negative controls | yes |
| L-lua | our own typed Lua dialect (D20), compiling to plain Lua: grammar, checker, emitter, scan, lints; its own spec comes first | that lane's §9.2 | its negative controls | yes |
| L* | Each other language: emitter, scan and lints, the proof step (D13) | that language's §9.2 | its negative controls | yes |
| C* | Host capabilities in Warrant (§12.1), deferred | its own spec | that spec's controls | yes |

W1–W3, G0, T1–T6, P1 and P2 need no Kiln work. K1 and K3–K6 are language-pack work (KILN17
phase 3); K2 and K9 need phase 2; K7 and K8 need phases 2 and 3 and, for narrow `exec` keys,
phase 5 with qualified isolation. KILN17 is a draft, and none of its plugin core exists yet.

## 12. Threat model and limits

- **Structurally impossible, within the checks' reach:** a consumer importing implementation code
  through a declared edge, an alias, a deep import, a path, a URL or a literal dynamic import.
  Every route either needs an edge, which the policy sees, or is refused by the scan. This holds
  while every file parses and the KILN05 sandbox holds.
- **Made visible, not impossible:** reliance on unpromised *behaviour*. Shattering finds it only
  where a test exercises it. Reliance no test observes passes the consumer's tests, and a composer
  catches it only if its integration tests exercise it. H2 appears only after something fails.
  VER36 §13 made the same point, and it still holds.
- **Type erasure.** Interfaces and brands vanish at runtime. JavaScript callers, JSON-parsed
  objects and `Proxy` values can carry anything; entry validators (§4.4) and unbranded conformance
  vectors are the defence. A cast can hide in a generic helper outside the lint's view. Node's type
  stripping runs code `tsc` rejects, and the mandatory `tsc --noEmit` closes that only where it
  runs. Lints are friction, not proof (CLAUDE.md rule 19).
- **Invisible to static checks:** `eval` and `new Function`; module loader hooks (the repo's
  `tests/resolve-ts.mjs` hooks are admitted by exact digest from a closed list the TypeScript pack
  carries, since several variants exist; generated and stub packages need none); prototype pollution and
  monkey-patched built-ins; reflection through values typed `unknown`; side channels through files,
  environment or network. Those last are host services, governed by rules 17–19, not by this spec.
- **Doubles are only as honest as the generator.** A generator bug can weaken every kit at once.
  Shatter coverage, negative controls and drift checks, and later mutation testing of the
  generator, are defences, not proofs.
- **Conformance gaps.** An implementation can break a promise the suite does not test, and H2 then
  blames a caller. Every §5.6 promise has a generated test; model traces cover the rest only within
  their budget.
- **Virtual time only.** Timing is shattered inside doubles. Real races between real
  implementations in a composer are not, and performance is not a promise in this profile.
- **Justifications are free text**: the plugin checks shape, presence and freshness, review checks
  truth. **Traced reads** inherit KILN04's limits; without them, keys are coarser, never skipped.

### 12.1 Future direction: host capabilities in Warrant (D19)

`required_capabilities.json` stays for now, for historical reasons, and is eventually retired. The
direction is that host services are themselves Warrant contracts, either an importable
`file::env`-style module or dedicated `.warrant` files, so the injected interface is narrow and can
do nothing outside what it declares. This spec does not design that. Until then, Warrant contracts
describe library behaviour, host authority stays in `required_capabilities.json` and the capability
generator (CLAUDE.md rules 17–19), and a `node-fs` implementation declares its grants there.

## 13. Open questions for the owner

None are open. D15 to D19 answered r1's five questions, and D20 answered r2's Q6.

### Contradictions with existing specs

None of these texts is edited here.

- **VER36 r6 (unpushed):** packages `-contract`, `-contract-doubles`, `-contract-armory` against
  D2's names; per-caller views (V5) and coupling to KILN21's cutoff eligibility against D10; its
  §13 ("does not make Hyrum's law impossible") needs §12's reconciliation.
- **KILN21:** interface cutoff against D10. Superseded, except for the watermark.
- **TW05, "Runtime checks":** failures "must include ... actual value where available", against
  W3703 and §4.3 (CWE-209). Contract guards name the refinement, never the value.
- **VER04 §7:** refuses overlapping `rejects` with different errors (W3707 admits them) and
  requires steps, heap and depth bounds on every operation with hostile input (interface
  operations carry none).
- **KILN07; build-tool-package-inputs.md §4.1:** one `@recipe` per package, and unknown `@`
  namespaces refused (`BUILD_INPUTS_SCHEMA`); `@actions:` needs A4.
- **KILN04:** shadow-only, reuse-oriented ("nothing is skipped because of this spec alone") and
  scoped to legacy BUILDs; failing on an undeclared read is a new use of its traces.
- **KILN17:** `gate` is core-owned, so the policy plugin cannot tap it (§7.1); plugins are Go-only,
  so the TypeScript scan uses the Go parser or an `exec` step (§7.3).
- **CLAUDE.md rule 17:** a Warrant file system contract is a second source for a file-system-shaped
  interface until §12.1's direction is taken.

## 14. Change record

- **2026-12-23, r1.** First draft, from the owner's decisions of 2026-12-22 and 2026-12-23. Reuses
  VER36 r6's error model, doubles and conformance ideas, and the round-6 review's TypeScript
  pitfalls (M-12 to M-15): type stripping, casts, deep imports, and BUILD chain-installs as install
  mechanics rather than edges.
- **2026-12-23, r2.** Owner decisions D14 (no regenerated implementations; opt-in one-shot stub),
  D15 (generated TypeScript front end) and D16–D19 (composers, factory-only implementations,
  source location, capabilities). From adversarial review: mandatory shim and double schedules;
  normalised manifest and `warrant.lock.json`; self-contained packages and an exact extractability
  recipe; the interim drift sweep and an exact drift set; a closed specifier whitelist; further
  lints; seed artifact; conservative keys for unverified actions; naming for other lanes; slices
  re-ordered.

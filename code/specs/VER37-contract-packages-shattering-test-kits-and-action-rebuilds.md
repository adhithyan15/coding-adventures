# VER37 — Contract packages, shattering test kits and per-action rebuilds (TypeScript first)

| | |
|---|---|
| **Status** | Draft for owner review, 2026-12-23. Specification only: nothing here is implemented, and no code lands with it. Warrant and JSON fragments are **sketches** that no checker has run. |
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

What slips through is caught at a composer and classified as a caller-side violation (§8.6); §12
says plainly what remains possible.

**Second, make Kiln's rebuild decisions structural**, read from the graph with no cutoff logic.
An interface change rebuilds its test kit, every implementation, every consumer and the composers
above them. An implementation's internal change rebuilds that implementation and the composers that
import it, and nothing else. A composer that fails while the implementation's conformance passes
means a caller relied on behaviour the contract never promised: fix the caller. Inside a package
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
| D2 | Roles by name: `*-contracts` and `*-test-kit` are generated by Warrant and **committed**; `*-implementation` is scaffolded once with a stub, then owned by its author. | §2, §3.7, §6 |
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

## 2. Package roles, naming and dependency rules

### 2.1 Roles

A role is read from the **last** suffix of the package's directory name, which is also its npm
name after `@coding-adventures/`. No field and no list decides it.

| Role | Name | Holds | Made by |
|---|---|---|---|
| **Contracts** | `<contract>-contracts` | interfaces, branded refinement types and guards, records, error codes, factory interfaces; no behaviour beyond validation | Warrant; committed; drift-checked |
| **Test kit** | `<contract>-test-kit` | doubles, shattering, hostile and fuzz vectors, the conformance suite, the composer shim | Warrant; committed; drift-checked |
| **Implementation** | `<contract>-<variant>-implementation` | one implementation of one contract, e.g. `filesystem-memory-implementation` | scaffolded once, then its author |
| **Consumer** | any other name | code that *uses* contracts | people |
| **Composer** | an app, or see Q2 | code that *constructs* implementations and wires them into consumers | people |

`<variant>` is one or more lowercase words (`memory`, `node-fs`, `blockchain-git`).

### 2.2 The rules

The **closure** of a package P is P's direct edges of every kind (runtime, dev, peer, build),
followed transitively through runtime and peer edges: everything P's build or tests can load.

| # | Rule | Overridable? |
|---|---|---|
| R1 | A `*-contracts` package depends at runtime only on other `*-contracts`; its dev edges are toolchain and test infrastructure. | No |
| R2 | A `*-test-kit` depends on contracts and test infrastructure (`test-bootstrap`) only. | No |
| R3 | No `*-implementation` is in the closure of a `*-contracts` or `*-test-kit`. | No |
| R4 | A `*-implementation` depends on contracts (its own and its collaborators') and, as dev edges, on test kits. No implementation or composer is in its closure; collaborators arrive through constructor parameters typed by contracts (CLAUDE.md rule 16). | No |
| R5 | Every edge whose target is, or whose target's closure contains, a `*-implementation` needs a **justification** (§7.2). Dev edges count: tests cannot depend on the real one. | It *is* the justification |
| R6 | A package holding a justified edge is a composer. Depending on a composer therefore needs a justification too (R5), so consumers never import composers. | Only for a composer |
| R7 | Every contract with constructible objects declares a factory interface. Consumers receive factories, or built objects, by injection. | No |
| R8 | An intermediate composer's public surface returns only contract types; it never exports an implementation class or type. | No |

R5 and R6 mean the policy plugin never needs a list of composers: it checks edges and closures,
and the composer role is *earned* by holding a justified edge.

```
  filesystem-contracts <------------------ filesystem-test-kit
     ^        ^      ^                         ^        ^
     |        |      +--- filesystem-memory-implementation (dev: test kit)
     |        |                         ^
     |   note-index (consumer; dev: test kit)
     |        ^                         . justified
     +--- note-index-app (composer, code/programs) ....
```

### 2.3 Composers

**Applications** under `code/programs/<lang>/` are composition roots. **Intermediate composers**
under `code/packages/<lang>/` take N contracts and return an interface, for example
`composeBlogStorage(deps): BlogStorageFactory` built from a memory file system and an LRU cache
implementation. Composers' tests run real implementations, which is where integration behaviour
is checked and where a slipped-through reliance shows up (§8.6). A composer SHOULD wrap real
implementations in the test kit's shatter shim in its tests (§5.8).

### 2.4 Factory interfaces

Every object a consumer needs but cannot build comes through a factory interface declared in the
contract (D4, R7). A consumer needing one file system per tenant takes a `FileSystemFactory`
(`import type` from `filesystem-contracts`) and never names a class. The expression
`new MemoryFileSystemFactory()` is written only in a composer. Factories are ordinary ports, with
their own promises ("each `create` returns an independent, empty file system"), doubles and
conformance tests.

## 3. The Warrant surface for defining interfaces

### 3.1 Where a contract lives

The canonical source is language-neutral, `code/specs/contracts/<contract>/<contract>.warrant`,
with literal vectors in `vectors/` beside it (specs first, repo standard 8). Every generated
package carries a byte copy as `contract.warrant`, so a package handed to someone describes itself.
Q4 asks the owner to confirm the location.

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
| W3703 | Error fields may not be `Text` or `Bytes`: errors carry codes and small typed facts, never input (CWE-209). |
| W3704 | A float result without a `tolerance` row is refused. |
| W3705 | Names that change language protocols are refused: `then`, `toJSON`, `toString`, `valueOf`, `constructor`, `__proto__`, `prototype`, plus VER36 §3.2's per-lane lists. |
| W3706 | **Warning, oversized interface:** more than 8 operations on a port, or 5 parameters on an operation, suggests a split by responsibility. |
| W3707 | `rejects` rows MAY overlap with different errors; the choice is then UNSPECIFIED unless `errors: first_in_listed_order` is promised. |
| W3708 | A port with constructible objects and no factory port is refused (D4). |
| W3709 | Capability parameters, path literals and host names are refused (CLAUDE.md rules 17–18); host authority stays with implementations and composers. |

### 3.6 What Warrant generates

| From | Into `*-contracts` | Into `*-test-kit` | Into a new `*-implementation`, once |
|---|---|---|---|
| `refine` | brand, `is`, `parse` | boundary and just-outside generators | — |
| `record`, `variant` | readonly types, frozen constructors | value generators, extra-field shattering | — |
| `error` | codes, `ContractError` subtype, `isXError` | every-code scheduling | — |
| `port` | interface, entry validators | stub, spy, mock, hostile double, shim | one class per port, bodies throwing `UNIMPLEMENTED` |
| `promise` | doc comments | the shattering table | — |
| `state`, `example`, `claim` | — | model-backed fake, conformance suite | — |
| the contract | `package.json`, `tsconfig*.json`, `BUILD`, `BUILD_windows`, `README.md`, `CHANGELOG.d/`, `required_capabilities.json` (no grants), `contract.warrant` | the same | the same, plus `tests/conformance.test.ts` |

### 3.7 Regeneration and drift

Generated packages are committed (D2), so reviewers read what consumers compile against. For
each `*-contracts` and `*-test-kit` package, a **drift** action regenerates from the canonical
source with the pinned generator and compares every file byte for byte. A difference, an extra
file or a missing file is `VER37_GENERATED_DRIFT`; the fix is always "regenerate and commit". The
generator is an input of the drift action, so a generator change re-runs every drift check, and
the PR that changes it commits the regenerated packages. Generated packages also carry their own
`@actions:` shards (§8.2): the generator appends a shard only when replaying the existing log
gives a different declaration from the one it wants, so regeneration stays append-only. The
generator never writes into an existing `*-implementation` directory (`VER37_SCAFFOLD_OVERWRITE`),
whatever flag is passed.

## 4. The generated `*-contracts` TypeScript package

### 4.1 Layout and `package.json`

`code/packages/typescript/filesystem-contracts/` holds the generated files of §3.6, plus
`src/index.ts` (the only entry: explicit named re-exports, no `export *`), `src/refinements.ts`,
`records.ts`, `errors.ts`, `ports.ts`, `enter.ts`, and `tests/generated.test.ts`, which checks that
the guards accept every boundary value and refuse every just-outside one.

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
  "devDependencies": { "@coding-adventures/test-bootstrap": "file:../test-bootstrap", "typescript": "^5.0.0" },
  "warrant": { "generated": "contracts", "contract": "filesystem", "source": "sha256:<hex>", "generator": "sha256:<hex>" }
}
```

- **`exports` names one entry**, so Node refuses deep imports. The scan refuses them too (§7.3),
  because tests run with type stripping and a loader hook could otherwise let one through.
- **Consumers read `dist/`, never `src/`.** About 50 TypeScript packages already point `main` at
  `dist`. `tsconfig.json` extends `../tsconfig.base.json` with `removeComments: true`,
  `sourceMap: false` and `declarationMap: false`, so the built surface has no comments or
  positions and keys can follow output digests (§8.3).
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
  is frozen after construction.
- **No input in errors.** Fields are typed facts (W3703). `message` holds the code's name for
  humans, but it is not part of the contract: doubles replace it with random text, and reading it
  is linted (§7.4).
- **Throwing, not `Result` objects** (VER36 round 6, M-15). `Result<T, E>` becomes a return of
  `T` or a thrown `ContractError`; for an `async` operation, a `Promise<T>` that rejects. An async
  operation never throws synchronously. Callers assert on codes:
  `assert.rejects(p, (e) => isFileSystemError(e) && e.code === "NOT_FOUND")`.
- `UNIMPLEMENTED` is reserved in every contract for scaffolds; conformance treats it as failure.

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
every parameter guard and throws `INVALID_ARGUMENT`. Scaffolds call it first in every method
(§6.1), and conformance passes unbranded values to check it (§5.6). This is TypeScript's form of
"unknown becomes a runtime check".

The package contains no class implementing a port, no default backend, no factory instance, no
host API, no `export *` and no `any` in a public signature.

## 5. The generated `*-test-kit`

### 5.1 Layout

The same generated files as §4.1, with `src/` split into `doubles/` (stub, spy, mock, hostile,
fake), `shatter/` (seeds, schedules, dimensions, virtual time), `vectors/` (examples, hostile,
fuzz), `conformance/` (the suite, and comparison modulo unspecified dimensions) and the shim. The
entry exports `shatterTest`, the doubles, the vectors, `registerConformance` and `shim`.
`tests/self-check.test.ts` checks the kit itself (§5.7). `fixtures/negative/` holds sabotaged and
weakened doubles, never exported or published. Runtime dependencies are `filesystem-contracts` and
`test-bootstrap` (PRNG, shrinking, the VER05 property engine). No host API, clock or timer is used
(rule 17).

### 5.2 Kinds of double

Consumers get doubles only from the `kit` that `shatterTest` passes in, so the kit controls seeds
and schedules. A double built any other way is a lint error (§7.4).

```ts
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

### 5.3 The shattering table

For each dimension, the promise forms (sketch) and what the doubles vary when the contract leaves
it UNSPECIFIED. A promised dimension is honoured exactly and never varied.

| Dimension | Promise forms | When unpromised, the double varies |
|---|---|---|
| Collection order | `order: ordered_by <key>`, `insertion`, `stable` | mandatory schedules first (reversed, rotated by one, sorted descending, sorted by a wrong key), then random permutations |
| Async timing | `timing: completes_in_call_order`, `resolves_before_next_call` | mandatory schedule first (concurrent calls settle in reverse call order), then random numbers of microtask and virtual macrotask turns per settlement |
| Concurrency | `concurrency: linearizable`, `serialised`, `single_caller` | internal steps of concurrent calls interleave, so partial states are visible; under `linearizable`, a random linearisation order |
| Result aliasing | `result: fresh`, `shared_readonly` | a returned array may be a view of an internal buffer that a later call overwrites |
| Input aliasing | `input <p>: copied_at_call`, `borrowed_until_settled` | the double reads an input buffer late, after settling |
| Choice among errors | `errors: first_in_listed_order` | a random code among the applicable `rejects` rows (W3707) |
| Error text | none, ever | `message` and `stack` are random; only `code` and declared fields are stable |
| Values in a refinement | a `state` model, `ensures` or `example` pins them | unpinned results drawn boundary-first (min, max, min + 1, max − 1, then random); for text, shortest, longest, multi-byte and combining forms where allowed |
| Partial work | `partial: all_or_nothing`, `prefix` | a failing write may leave a prefix behind, or (without `prefix`) any legal state |
| Floats | `tolerance: exact`, `within <abs> <rel>` (required) | perturbed within the tolerance, both ends included |
| Determinism | `deterministic` (equal calls on equal abstract states agree) | equal calls return different legal results where the model allows |
| Extra fields | `extensibility: closed` | extra string- and symbol-keyed properties, named from the seed |
| `toString`, `toJSON`, inspection | `display`, with vectors | `toString`, `toJSON`, `Symbol.toPrimitive` and `util.inspect.custom` return random text |
| Identity | `result: fresh` / `shared_readonly` | equal results are distinct objects; calls never share an object unless promised |

**Virtual time.** The kit owns a seeded queue of pending settlements, drained in permuted order
through `queueMicrotask` chains of random depth. There is no real delay, so tests stay fast and
reproducible. Settlements still pending when the body returns are reported as `VER37_UNSETTLED`
(a forgotten `await`).

### 5.4 Seeds, replay and shrinking

**Seeds** are `SHA-256("ver37-seed/1", the action's key over its other inputs, test name)`: they
change whenever the action's inputs change, and a cached pass stays valid while they do not. The
daily full run (KILN00 §10.5) adds the date, so every test meets fresh seeds daily. **Runs per
test:** on the first run the kit records which open dimensions the test touched, then re-runs the
body once per applicable mandatory schedule and K random ones (3 in pull requests, 32 daily). A
test touching no open dimension runs once. The multiplier is unmeasured; slice T4 measures it.
**Replay and shrinking:** a failure prints seed, dimension, schedule and a one-line replay
command; values shrink with `test-bootstrap`'s shrinkers (VER05), and schedules shrink towards the
smallest permutation and fewest turns that still fail. **No retries:** a seed-dependent failure is
a reliance bug in the caller, never "flaky"; one found by the daily run is filed against the
caller.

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

An implementation registers its factory once, in the scaffolded `tests/conformance.test.ts`:
`registerConformance(() => new MemoryFileSystemFactory())`. The suite contains:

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

`shim(realFactory)` wraps a real implementation in a composer's **tests**. It passes calls
through, then re-shatters the open dimensions of each result: it reorders unordered lists, adds
extra fields and replaces error text. A real implementation that *happens* to return sorted names
then cannot hide a consumer's reliance on sorting. Importing the shim from a composer's `src/` is
`VER37_SHIM_IN_SHIPPING_CODE`.

## 6. The `*-implementation` scaffold and its ownership

### 6.1 What the scaffold writes

`warrant new-implementation filesystem memory --lane typescript` creates
`filesystem-memory-implementation/`, only if the directory does not exist. Its `package.json` has a
runtime edge to `filesystem-contracts`, a dev edge to `filesystem-test-kit`, one `exports` entry and
`main` at `dist`. `src/index.ts` has **one class per port**, each implementing exactly one
interface:

```ts
export class MemoryFileSystem implements FileSystem {
  constructor(private readonly limits: Limits) {}
  async readFile(path: Path): Promise<Uint8Array> { enter.readFile(path); throw unimplemented(); }
  // ... every other operation the same way: guard first (types are erased), then UNIMPLEMENTED
}
export class MemoryFileSystemFactory implements FileSystemFactory {
  create(limits: Limits): FileSystem { enter.create(limits); return new MemoryFileSystem(limits); }
}
```

It also writes `tests/conformance.test.ts` (§5.6), `BUILD`, `BUILD_windows`, `README.md`,
`tsconfig*.json`, `CHANGELOG.d/` with a first `@actions:` shard, and a `required_capabilities.json`
that grants nothing. The scaffold compiles, and its conformance fails on every operation, on
purpose. The gate has no "scaffold" exemption, so it cannot merge until it passes.

### 6.2 Ownership, and when the contract changes

After scaffolding the package belongs to its author (D8). They add private modules, internal
tests, data structures, and edges to other contracts whose objects they receive by injection. No
generator writes into it again. It stays small: one contract, one class per port.

| Contract change | What the author sees |
|---|---|
| New operation, or new member of a record it builds | `tsc` fails: the class no longer satisfies its interface |
| New error code or new promise | `tsc` passes; conformance fails on the new promise or the new code's vectors |
| Weakening: a promise removed, a code removed or renumbered, a refinement widened | needs VER29 §5.3.1's `Contract-Change-Accepted` trailer; consumers that relied on the old promise now fail against doubles that shatter it |
| Doc comment only | nothing: the contracts' built surface is byte-identical (§8.3) |

`warrant contract-sync <dir>` reports missing methods, new codes and new promises. It never edits.

## 7. Enforcement

### 7.1 Where each check runs

Kiln core knows none of this (D9). Each check is a plugin or language-pack step producing neutral
data or evidence.

| Check | Runs as | Language-aware? |
|---|---|---|
| Edge rules R1–R8, justifications, imports against edges | `contracts-policy` plugin on `verify`, reading `kiln.deps/1`, `kiln.imports/1` and name suffixes; its evidence is required by the `gate` policy | No |
| `package.json` → `kiln.deps/1` | npm pack, `dependencies` hook | Yes |
| Sources → `kiln.imports/1`, and the syntactic lints | TypeScript pack, one parse (§7.3) | Yes |
| Type-aware lints and `tsc --noEmit` | TypeScript pack, an `exec` step running `tsc` | Yes |
| Drift (§3.7), extractability (§7.6) | `exec` steps added by `contracts-policy`, argv from the pack | Only the argv |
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
    "reason": "note-index-app is the composition root; it picks the in-memory file system so the web build needs no host file access.",
    "issue": 12345
  }
}
```

The npm pack copies each one onto its edge. A justification with no matching dependency, or on an
edge that needs none, is `VER37_STALE_JUSTIFICATION`, so they cannot rot.

**Proposed KILN17 amendment.** KILN17 is not edited here; the owner accepts these as a unit.

| # | Amendment |
|---|---|
| A1 | **`kiln.deps/1` is defined** as canonical JSON: `{"schema":"kiln.deps/1","package":"<id>","edges":[{"to":"<id>","kind":"runtime"\|"dev"\|"peer"\|"build","origin":"<text>","justification":{"reason":"<text>","issue":<n>}}]}`. Edges are unique and sorted by `(to, kind)`. `origin` is at most 128 bytes of pack text for diagnostics (`package.json#dependencies`). `justification` is optional; `reason` is 16 to 512 bytes of UTF-8 without control characters; `issue` is an integer from 1 to 2³¹−1. The core uses edges as graph edges and passes justifications to plugins **without interpreting them**. |
| A2 | **`kiln.imports/1` is new:** `{"schema":"kiln.imports/1","package":"<id>","files":[{"path":"<rel>","imports":[{"to":"<id>"\|null,"subpath":"<text>","form":"static"\|"type"\|"dynamic"\|"require"\|"reexport","resolved":"in-package"\|"package"\|"escape"\|"unresolved"}]}],"unscanned":["<rel>"]}`, files sorted by path. A language pack produces it. |
| A3 | **A built-in `actions` step on `declare`**: a language-neutral, core-owned `derive` step, like `rule-expand`, that expands `@actions:` keys from the replayed log over the tracked file listing (§8.2). |
| A4 | **`changelog-log` admits the `@actions:` namespace**, through the reserved-`@` mechanism of build-tool-package-inputs.md §4.1, which already proposes the KILN07 key-namespace amendment. No further KILN07 change. |

**The check.** For each package the plugin computes the closure (§2.2) and applies R1–R8:
`VER37_FORBIDDEN_EDGE` for R1–R4, R7 and R8 (never overridable),
`VER37_UNJUSTIFIED_IMPLEMENTATION_EDGE` for R5 and R6, and `VER37_MALFORMED_JUSTIFICATION`.

### 7.3 The TypeScript import scan

The scan parses every `.ts`, `.mts`, `.js` and `.mjs` file of the package, tests included, with
the repo's Go TypeScript parser (`code/packages/go/typescript-parser`, grammar `ts5.8`). It records
import declarations, `export ... from`, `import()`, `require()` and `import type`.

- A bare specifier with no edge in the package's `kiln.deps/1` is `VER37_UNDECLARED_IMPORT`; any
  subpath of another package is `VER37_DEEP_IMPORT`, whatever its `exports` map allows; a
  non-literal specifier (`import(name)`, `require(x)`, `createRequire`) is
  `VER37_UNSCANNABLE_IMPORT`.
- A relative specifier that leaves the package directory is `VER37_IMPORT_ESCAPES_PACKAGE`. This
  closes the most direct bypass, `import "../filesystem-memory-implementation/src/store.ts"`, which
  needs no edge at all.
- A file the parser rejects goes into `unscanned`, which in any contract-using package is
  `VER37_UNSCANNED_FILE`: a failure, never a pass. The `ts5.8` grammar has known gaps (its README;
  `ts58_grammar_gaps_test.go`); pilot files must parse, and gaps found are fixed in the grammar.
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
| `VER37_SUPPRESSION` | syntactic | `@ts-ignore`, `@ts-expect-error`, `@ts-nocheck`, and disable comments naming these rules |
| `VER37_DOWNCAST` | type-aware | narrowing a contract port or record to a non-contract type, by `as`, a user type guard or `instanceof` |
| `VER37_ERROR_TEXT_READ` | type-aware | `.message`, `.stack`, `String(e)`, `` `${e}` ``, `e.toString()` or `JSON.stringify(e)` where `e` may be a `ContractError`; regular expressions, `includes`, `startsWith` or `split` on such text |
| `VER37_REFLECTION` | type-aware | `Object.keys`, `Object.entries`, `Reflect.ownKeys`, `.constructor`, `Object.getPrototypeOf`, `JSON.stringify`, `structuredClone` on contract values |
| `VER37_HAND_ROLLED_DOUBLE` | type-aware | in a consumer or composer, a value typed as a contract port that does not come from the test kit (object literal, class or `Proxy`); hand-written fakes do not shatter |
| `VER37_SHIM_IN_SHIPPING_CODE` | syntactic | an import of the test kit from `src/` |
| `VER37_BUILD_SMUGGLE` | syntactic, over `BUILD*` | `--prefix ../<pkg>` chain-installs of packages outside the closure; chain-installs are install mechanics, not edges (VER36 round 6, M-15c), so they may install only what `package.json` declares |
| `VER37_GLOBAL_STASH` | syntactic | writes to `globalThis`, `Symbol.for` and `process.binding`: side channels between implementations and consumers |

The syntactic tier over-approximates (it may flag `.message` on a non-contract error). Where the
type-aware tier runs, it is authoritative and clears those findings.

### 7.5 SRP: one class implements one interface

In a `*-implementation` package, a class's `implements` clause plus everything it inherits names
**at most one** contract port. TypeScript is structural, so the type-aware tier also refuses an
instance of one class that flows into two different port types. Every exported class implements
exactly one port, and helpers stay unexported. All three are `VER37_MULTIPLE_INTERFACES`. A
package implements **one contract**, with one class per port of it (Q3).

### 7.6 The extractability check

D6's "hand it to someone", run mechanically. For each `*-implementation`, an `exec` step under
KILN05 isolation gets a work root holding **only** its declared closure, `npm pack`ed (the
implementation, its contracts, its test kits, `test-bootstrap`, and the pinned toolchain), with no
checkout, no siblings and no network. It runs `npm ci --ignore-scripts`, `build`, and conformance.
Failure is `VER37_NOT_EXTRACTABLE`. A pass is evidence that the package is small and
self-contained, not a security claim.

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
| `@actions:action:<name>` | `{rule, inputs, uses, outputs, why}` | One action. `rule` names a pack rule that supplies argv; `inputs` and `outputs` are package-relative patterns; `uses` lists `{package, artifact}` (§8.3). |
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
{"key":"@actions:action:build","previous":[],"value":{"rule":"ts-build","inputs":["src/**/*.ts","tsconfig.json"],"uses":[],"outputs":["dist/**"],"why":"Compile the contract to its public surface."}}
{"key":"@actions:publish:surface","previous":[],"value":{"from":"build","outputs":["dist/**/*.js","dist/**/*.d.ts"]}}
{"key":"@actions:action:drift","previous":[],"value":{"rule":"warrant-drift","inputs":["**"],"uses":[{"package":"typescript/warrant-compiler","artifact":"tool"}],"outputs":[],"why":"Regenerate from the canonical contract and compare bytes."}}
{"key":"@actions:each:test","previous":[],"value":{"rule":"ts-node-test","over":"tests/*.test.ts","inputs":["{match}","src/**/*.ts","tsconfig.test.json"],"uses":[{"package":"typescript/test-bootstrap","artifact":"surface"}],"outputs":[],"why":"One action per test file."}}
```

The drift action's read of `code/specs/contracts/filesystem/**` is declared with an
`@inputs:reads:` key in the same log, never with a row in the build tool's hard-coded registries.

### 8.3 Keys from output digests

A consumer's action is keyed on the **digests of the artifacts it uses** (KILN17 §8.2), not on the
keys of the actions that produced them.

- The contracts' `surface` is built without comments, source maps or declaration maps (§4.1). A
  doc-only edit to the `.warrant` regenerates `src/` and re-runs `build`, but the surface bytes are
  identical, so nothing downstream runs. The price is that editors lose JSDoc from the `.d.ts`; the
  README and `contract.warrant` carry the documentation.
- An implementation publishes its own `surface`, which only composers use.
- A consumer's `build` uses only the contracts' `surface`; its test actions also use the test kit's.
  A change to the doubles alone re-runs consumers' tests and implementations' conformance, but not
  consumers' builds.

### 8.4 Traced reads verify the declarations

Each action runs with KILN04 read tracing. Every observed read must match the action's `inputs`,
the files of the artifacts it `uses`, or its toolchain closure. Anything else is
`VER37_UNDECLARED_READ`: an **error**, not a cache miss (D11). A write outside `outputs` is
`VER37_UNDECLARED_WRITE`. A declared input never read is a warning, since over-declaring costs
rebuilds, not soundness. Where the tracer is not qualified for a host (KILN04 §13), the package's
declarations are `unverified` and it is treated as a single action keyed on all its inputs: more
rebuilds, never a skip. This reuses KILN04's recording and manifests without editing KILN04; what
is new is the policy turning a mismatch into a failure.

### 8.5 What rebuilds, by change

| Change | Actions that run | Actions that do not |
|---|---|---|
| Internals of `filesystem-memory-implementation` | its build, unit tests, conformance, extractability; the composer's build and tests | all of contracts, test kit and `note-index` |
| `.warrant`: a new operation | contracts and test kit; every implementation's build (fails `tsc` until the method exists) and conformance; consumers; composers | none downstream |
| `.warrant`: doc comment only | contracts and test kit drift and `build` | everything downstream: surfaces are identical |
| Generator change to doubles only | test kit drift and `build`; consumers' test actions; implementations' conformance | consumers' and implementations' builds |
| One test file in `note-index` | that file's test action | the build and other test files |
| One blog article (second pilot) | that article's render action | other articles, unless a shared input's digest changed |

### 8.6 The Hyrum diagnosis

`hyrum-diagnosis` is an `observe` step on `run:done` (KILN17 §3). It reads the redacted event
snapshot (which actions ran, with package, role from the suffix, kind, and result) and writes a
report. It never passes or fails the run: the failure has already failed it.

| # | Observation | Verdict |
|---|---|---|
| H1 | A composer test fails, and an implementation in its closure fails conformance at this head | `implementation-fault: <implementation>` |
| H2 | A composer test fails, and every implementation in its closure passed conformance at this head, against the test kit digest in the closure | `caller-reliance`, a caller-side Hyrum violation; candidates are the closure's consumers of the involved contracts and the composer itself, ranked by appearance in the failing test's structured stack frames |
| H3 | A consumer test fails under some seeds and passes under others | `caller-reliance (seed-dependent)`, with the replay command |
| H4 | A test kit self-check fails | `test-kit-fault`; verdicts depending on that kit become `undiagnosed` |
| H5 | Conformance evidence is missing, stale or unverified for an implementation in the closure | `undiagnosed`; the diagnosis never guesses |

H2 is the owner's rule: someone has snuck in a Hyrum's-law change, so fix that caller, either by
removing the reliance or by adding a promise (a contract change, so everyone rebuilds: the honest
price). Rarely the cause is a conformance suite too weak to catch a broken promise (§12); the fix
is then a new vector.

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
| `filesystem-memory-implementation` | implementation | scaffolded, then written; stores nodes in a `Map`, so `readDir` naturally returns insertion order, which the contract does not promise |
| `note-index` | consumer | `buildIndex(fs: FileSystem, dir: Path): Promise<readonly string[]>`: the titles of the `.md` files in `dir`, sorted by title |
| `note-index-app` | composer, in `code/programs/typescript/` | builds a `MemoryFileSystemFactory`, seeds notes, calls `buildIndex` |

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
extractability) and `note-index-app` (build, tests). No action of `filesystem-contracts`,
`filesystem-test-kit` or `note-index` runs. This holds at package level on today's build tool and
at action level under Kiln. *Negative controls:* add
`import "../filesystem-memory-implementation/src/trie.ts"` to `note-index`, which must give
`VER37_IMPORT_ESCAPES_PACKAGE`; add the implementation as an unjustified `devDependency` of
`note-index`, which must give `VER37_UNJUSTIFIED_IMPLEMENTATION_EDGE`.

**A2. A contract change rebuilds all implementations and consumers.** Add
`op rename(from: Path, to: Path)` to `FileSystem` and regenerate. Both generated packages change
and their drift checks pass. The memory implementation fails `tsc` ("missing `rename`") until its
author adds the method, then must pass the new conformance traces. `note-index` and
`note-index-app` rebuild. Then edit only a doc comment in the `.warrant`: under Kiln, the contracts
and test kit `build` actions run, their surface digests are unchanged, and **nothing else runs**.
Today's package-level build tool still rebuilds dependents; the difference is §8.3's measured
benefit. *Negative control:* hand-edit `filesystem-contracts/src/ports.ts` without changing the
`.warrant`; the check must give `VER37_GENERATED_DRIFT`.

**A3. A planted ordering or timing assumption in a consumer fails against the shattering
doubles.** Plant an ordering reliance: delete the `.sort()`, so titles follow `readDir` order. The
§5.2 test writes `b.md` then `a.md` and expects `["A", "B"]`. It must fail under the mandatory
"reversed" or "sorted descending" schedule, with certainty rather than by luck, printing the seed,
the dimension (`readDir.order`), the schedule and a replay command that reproduces it. Plant a
timing reliance in a separate test: start a `writeFile` of a cache entry without awaiting it, then
`readFile` the entry. The contract promises `linearizable` but not call-order completion, so the
double may linearise the read first; the test must fail under the mandatory reverse-settlement
schedule. *Negative control:* the
correct consumer of §9.1 passes every mandatory schedule and 32 random ones, so the failures come
from the plants, not noise.

**A4. A slipped-through assumption is flagged at the composer as a caller-side Hyrum
violation.**

To simulate the slip, point A3's planted ordering consumer, through the acceptance harness only,
at a **weakened test kit** fixture from `filesystem-test-kit/fixtures/negative/` whose `readDir`
order shattering is off, so names come back sorted; it stands for a generator bug. The consumer's
tests now pass: the reliance has slipped through. The composer's integration test writes `b.md`
then `a.md` into the real memory implementation, through the shim, and expects `["A", "B"]`. It
fails, because the implementation returns insertion order and the shim reverses it besides. The
memory implementation passes conformance at the same head, so the verdict is H2,
`caller-reliance`, with `note-index` listed first and `note-index-app` as the other candidate.

*Negative controls:* the weakened kit fails its own shatter-coverage self-check
(`VER37_SHATTER_COVERAGE`), so in the real repo the slip is also caught at the kit. A real bug
planted in the memory implementation (`readFile` returns stale bytes after an overwrite) fails
conformance, and the same composer failure is diagnosed H1, `implementation-fault`, not H2.

## 10. Ratchet and migration

- **New violations fail; existing ones are listed.** No package today has a `-contracts`,
  `-test-kit` or `-implementation` suffix, so the edge rules start with **zero** existing
  violations. The lints apply only to contract-using packages. A legacy package that adopts a
  contract may trip them on old code, such as syntactic `.message` reads on non-contract errors.
- **No baseline file.** A committed baseline would be a merge-conflict point, which D11 forbids.
  The gate instead also runs the lints at the merge base, as a cheap pure step memoised by bytes,
  and fails when any `(package, rule, file)` count at head exceeds the base count. Each run's
  report lists every existing site. A fix and a new violation in one file can cancel out; that
  weakness is accepted for the ratchet.
- **Phases.** In phase 1, edge rules, drift and the scan gate, while lints and stale
  justifications report only. In phase 2, the lints gate on new sites. In phase 3, traced-read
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
| W1 | Grammar: `v2 profile interface`, `port`, `refine`, numbered errors, `promise`, `async`, in the TypeScript `warrant-compiler` (Q1) | pinned parse trees for §3.2 and ten fixtures | each malformed fixture refused with its code | yes |
| W2 | Checker: W3701–W3709 | one passing and one failing fixture per rule | each failing fixture yields exactly its code | |
| T1 | Contracts emitter (§4) and drift check | `filesystem-contracts` generated; `tsc`, tests and drift pass | hand edit gives `VER37_GENERATED_DRIFT` | |
| T2 | Test kit: stubs, spies, mocks, legality checks | illegal scripted code refused at script time | out-of-refinement scripted value fails | |
| T3 | Test kit: hostile double, seeds, schedules, virtual time, §5.3 dimensions | a self-test per dimension | order-off fixture fails shatter coverage | |
| T4 | Hostile and fuzz vectors, conformance, doubles pass conformance, shim; **measure the run multiplier** | fake and hostile double pass over 256 seeds | `fresh`-breaking and unlisted-code fixtures fail | |
| T5 | Model-backed fake from `state` (VER04m mode P) | agrees with the model on 10,000 traces | a fake with one step changed fails | yes |
| T6 | `new-implementation` scaffold and `contract-sync` | compiles; conformance fails with `UNIMPLEMENTED` | second run gives `VER37_SCAFFOLD_OVERWRITE` | |
| P1 | The §9.1 packages, by hand on T1–T6 | all green on today's build tool | — | |
| P2 | A1 and A2 at package level on today's build tool | rebuild sets match §8.5's package rows | A1/A2 negative controls once K2 lands | |
| K1 | KILN17 A1–A2 accepted; npm pack emits `kiln.deps/1` with justifications | golden vectors for the pilot's `package.json` files | malformed and stale justifications refused | yes |
| K2 | `contracts-policy`: R1–R8 and gate wiring | A1's second negative control fails | a justified edge on a contracts package is still refused | |
| K3 | Import scan to `kiln.imports/1`; measure the parser against KILN17 §7.3 | every pilot file scanned; a vector per `form` | relative escape, deep, non-literal and unparseable each fail | |
| K4 | Syntactic lints | clean pilot | a fixture per code | |
| K5 | Type-aware lints; mandatory `tsc --noEmit` over tests | clean pilot | a fixture per code, including a structural two-port class | |
| K6 | Extractability | memory implementation passes in an isolated root | a fixture importing a sibling path fails | |
| K7 | KILN17 A3–A4: `@actions:` expansion and output-digest keys | §8.5's action rows on the pilot | a doc-only `.warrant` edit runs no consumer action | yes |
| K8 | Traced-read verification | pilot actions verified on Linux | a test reading an undeclared fixture gives `VER37_UNDECLARED_READ` | |
| K9 | `hyrum-diagnosis` | A3 and A4 verdicts as specified | A4's second negative control gives H1, not H2 | |
| P3 | §9.2 in full: A3, A4, and A1–A2 at action level | as specified | all §9.2 negative controls | yes |
| B1 | Blog pilot spec, from its measurement | owner review | — | yes |
| L* | Per language: emitters, scan and lints, the proof step (D13) | that language's §9.2 | its negative controls | yes |

T1–T6 and P1–P2 need no Kiln work. K1–K9 depend on KILN17 phases 1 and 2. KILN17 is a draft,
and none of its plugin core exists yet.

## 12. Threat model and limits

- **Structurally impossible, within the checks' reach:** a consumer importing implementation code
  through a declared edge, a deep import, a relative path or a literal dynamic import. Every route
  either needs an edge, which the policy sees, or is refused by the scan. This holds while every
  file parses and the KILN05 sandbox holds.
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
  standard `tests/resolve-ts.mjs` is admitted by exact digest only); prototype pollution and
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

## 13. Open questions for the owner

The recommended answer is assumed until the owner says otherwise.

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Which Warrant front end emits TypeScript first?** Rust's `warrant-grammar` is the reference and Go has VER04z; the TypeScript `warrant-compiler` already parses Warrant v0 with no runtime dependencies. | Extend the TypeScript `warrant-compiler` for the pilot, and add shared-fixture agreement with Rust before a second language emits from the same contract. |
| Q2 | **Do intermediate composers need a suffix?** R5–R6 make the role checkable without one, but D9 says roles come from suffixes. | Yes: `*-composition`, with applications under `code/programs/`. A package holding a justified edge with neither is refused. |
| Q3 | **One package per contract implementation, or one per class?** This spec puts one class per port in one package (`MemoryFileSystem`, `MemoryFileSystemFactory`). | Per contract implementation: a factory and its product share state and change together, and the package is still the unit you hand over. |
| Q4 | **Where does the canonical `.warrant` live?** | `code/specs/contracts/<contract>/`, language-neutral, with a byte copy in every generated package. |
| Q5 | **Host-service contracts versus capability interfaces.** CLAUDE.md rule 17 generates host-service interfaces from `required_capabilities.json`; a Warrant file system contract is a second source for a file-system-shaped interface. | Keep them separate for now. Warrant contracts describe library behaviour (an in-memory file system needs no authority); host authority stays in `required_capabilities.json` and the capability generator, where a `node-fs` implementation declares its grants. Revisit after the pilot (VER36 Q1). |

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
- **VER33 §3.1:** "Warrant produces tests, never implementations"; contracts hold generated runtime
  code and scaffolds write stub classes. VER04z G5 already plans emitters.
- **KILN07; build-tool-package-inputs.md §4.1:** one `@recipe` per package, and unknown `@`
  namespaces refused (`BUILD_INPUTS_SCHEMA`); `@actions:` needs A4.
- **KILN04:** shadow-only, reuse-oriented ("nothing is skipped because of this spec alone") and
  scoped to legacy BUILDs; failing on an undeclared read is a new use of its traces.
- **KILN17:** `gate` is core-owned, so the policy plugin cannot tap it (§7.1); plugins are Go-only,
  so the TypeScript scan uses the Go parser or an `exec` step (§7.3).
- **CLAUDE.md rule 17:** see Q5.

## 14. Change record

- **2026-12-23, r1.** First draft, from the owner's decisions of 2026-12-22 and 2026-12-23. Reuses
  VER36 r6's error model, doubles and conformance ideas, and the round-6 review's TypeScript
  pitfalls (M-12 to M-15): type stripping, casts, deep imports, and BUILD chain-installs as install
  mechanics rather than edges.

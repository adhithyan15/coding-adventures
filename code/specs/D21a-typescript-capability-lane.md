# D21a — The TypeScript Capability Lane: Generated Ports, a Simulated Host, Fault Plans and Generated Failure Suites

**Parent:** [D21 — Capability Cage](D21-capability-cage.md),
[Spec 13](13-capability-security.md),
[VER00 §6 (simulated host)](VER00-verified-shipping-program.md#6-the-simulated-host),
[VER00 §8.6 / §8.6.4 (generated modules; libraries take capabilities as arguments)](VER00-verified-shipping-program.md#864-libraries-take-capabilities-as-arguments).
**Related:** [TF01a](TF01a-typescript-test-bootstrap.md) (the test runner),
[VER05a](VER05a-typescript-pbt-engine.md) (property engine),
[VER06b](VER06b-typescript-fuzz-engine.md) (fuzz engine),
[VER08b](VER08b-runtime-capability-conformance.md) (runtime conformance),
[VER08c](VER08c-grammar-driven-capability-analyzer.md) (analyzers),
[B06](B06-zero-dependency-migration.md) (the Vitest exit),
[VER04g](VER04g-typescript-warrant-compiler.md) (TS Warrant),
the lesson
[Reusable code must receive host services through narrow interfaces](../../lessons.d/reusable-code-must-receive-host-services-through-narrow-interfaces.md).

**Status:** Specification only. No code ships with this document. Numbers in
section 2 were measured with `grep` over `src/` trees on the commit this branch
is based on; they are inventory estimates, not analyzer output (see §13).

---

## 0. Why this document exists

The owner's directive, which this spec implements:

> `required_capabilities.json` specifies all the capabilities you need,
> including file system access. You get interfaces auto-generated for you, and
> then tests that simulate all sorts of failure conditions that you have to
> manage when dealing with that capability, automatically, along with fuzzing
> tests, hostile inputs, etc.

and: reusable code does not talk to the filesystem, DOM, clock and so on
directly. It talks to **interfaces**; a test passes a **simulation** of the
host (including a simulated DOM), and only the application's entry point wires
the real thing.

VER00 and D21 already describe the destination for every language. They do not
say how the **TypeScript** lane gets there, and TypeScript is where the pressure
is: the Vitest exit (B06) keeps hitting packages whose tests need `node:fs`,
a temp directory, `jsdom`, or module mocking, because the code under test
reaches the host directly. This spec is the TypeScript lane's plan, written so
that it can be delivered **one small pull request at a time**, with every
existing package continuing to work unchanged until its own migration slice.

### 0.1 Two principles that shape everything below

1. **Incremental, never a flag day.** Each slice in §11 is useful alone, ships
   alone, and blocks nothing else (not the Vitest-exit waves, not unrelated
   packages). A package opts in by adopting generated ports; packages that do
   not opt in are not touched, and the gate's baseline (§10) is a ratchet that
   only tightens as packages migrate.
2. **TypeScript first.** The generator, the ports, the simulated host and the
   test kit are all written in TypeScript and live in the TypeScript tree. The
   manifest schema stays shared (`schemas/required_capabilities.schema.json`),
   so other lanes can adopt the same design later; they are not blocked on it
   and it is not blocked on them (§3.4).

### 0.2 What D21, VER00 and the existing lanes already give us

| Piece | State today | Used here as |
|---|---|---|
| Manifest schema, 11 categories / 17 actions | Exists (`schemas/required_capabilities.schema.json`) | The single input; extended only through D21 review (§5.3) |
| Simulated-host *concept*, fault plans, DOM two tiers | Designed (VER00 §6) | The model; this spec makes it concrete for TS |
| Libraries take capabilities as arguments, sealed construction, attenuation by descriptor | Designed (VER00 §8.6.4) | The binding model; §4 |
| Go `capability-cage` | `Backend` interface, but swapped by a **process-global** `WithBackend` | Prior art, and a counter-example (§3.4) |
| Rust `capability-cage` + `required-capabilities-compiler` | Taxonomy/manifest loader; compiler emits an HTTP client only | Prior art; not extended for TS (§3.1) |
| Dart `capability-cage` | Cage library per lane | Prior art |
| `capability-runtime-conformance` / VER08b | Rust runtime gate under seccomp/Landlock | The runtime layer this spec does not replace (§13) |
| `ca-capability-analyzer` (TypeScript) | Detects ambient fs/net/proc/env/time/random in TS source; `--strict` cross-checks the manifest | The static layer; extended with a "host-escape" rule set (§10) |
| `pbt`, `fuzz`, `test-bootstrap` (TS) | Exist | Engines the generated suites run on (§8, §9) |
| `dom-core` | Rust/C/C++ tree model, **no TypeScript or wasm binding**, ~180 lines in Rust | The eventual DOM backend; see §7.3 for why it is not the first one |
| TS Warrant compiler | v0 surface (`warrant-compiler`, VER04g) | §12 |

---

## 1. Architecture at a glance

```
required_capabilities.json            (one per package; shared schema)
        │
        ▼
 capability-ts-generator              (TS; reads manifest through a ManifestSource port)
        │  emits, deterministically, one file per package:
        ▼
 src/capabilities.generated.ts        LIBRARY: types only (what it ACCEPTS)
 src/boundary/bind.generated.ts       PROGRAM: constructs real handles (what it GRANTS)
 tests/capabilities.generated.test.ts GENERATED failure + hostile-input suite
        │
        │ imports types from
        ▼
 @coding-adventures/capability-ports  (types + read-only verify; zero host access)

   LIBRARY src/  ── receives handles as arguments ──►  never imports a host API

   TEST ─────────────────────────────┐        PROGRAM main ─────────────────┐
   imports                           ▼        imports                       ▼
   @coding-adventures/capability-sim  (test-only: in-memory fs, clock, rand,   capability-host-node
                                       env, stdio, net, proc, ui; fault plans)  (node:fs etc.; real handles)
   @coding-adventures/capability-testkit (matrix runner, hostile generators)
```

The same library code runs against both columns. The only difference is which
backend the **entry point or test** hands it.

---

## 2. Survey: what TypeScript code actually needs from the host

The interfaces in §5 are **consumer-shaped**: they are derived from what real
packages call, not from the whole of `node:fs`. Method: grep over
`code/packages/typescript/*/src` and `code/programs/typescript/*/src`
(test files excluded). Counts are of distinct package directories unless noted.
They are heuristic (regex tokens, comments included) and will be replaced by
analyzer output in slice 1c (§11).

| Host service | Packages touching it | Notes |
|---|---:|---|
| `console.log/error`, `process.stdout/stderr` | 125 | By far the largest. Most libraries should *return* text and let the program print; only programs need `stdout:write`. |
| DOM tokens (`document.`, `window.`, `HTMLElement`, `querySelector`) | 69 | Mostly programs (visualizers, web apps) plus `ui-components` (React). |
| `node:fs` / `fs/promises` import | 45 | See operation table below. |
| `node:path` | 38 | Pure string manipulation; **not** a host capability, but see §5.1: ports take `RelPath`, not native strings. |
| `Date.now` / `new Date()` / `performance.now` | 34 | |
| `node:crypto` | 25 | Mostly hashing (pure). Only `randomBytes`, `randomUUID`, `getRandomValues` are `rand:read`. |
| `process.argv` / `exit` / `cwd` | 25 | Not in the taxonomy; see §5.3. |
| `setTimeout` / `setInterval` | 22 | `time:sleep`. |
| `child_process` | 11 | `proc:exec`. |
| `Math.random` | 11 | `rand:read`. |
| `fetch(` | 11 | `net:connect`. |
| `process.env` | 9 | `env:read`. |
| `node:os` | 9 | tmpdir, homedir, platform. |
| `process.stdin` | 9 | `stdin:read`. |
| `node:net/http/https` | 4 | |
| `node:readline` | 3 | stdin line reading. |
| `worker_threads` | 0 | `thread` category has no TS consumer today. |

Of the **118 manifests still declaring `vitest`** (the brief said 123; measured
on this base), 23 import a Node host module in `src/`, 38 contain DOM tokens,
and 30 declare `jsdom`, `happy-dom` or Testing Library. These are the packages
whose Vitest exit is blocked, or only cosmetically unblocked, by direct host
access. (The 35 / 43 figures quoted earlier used a different counting rule;
slice 1c replaces both with a reproducible analyzer inventory.)

Filesystem members used, by call count across `src/` (sync and async forms
merged, rounded): `readFile` ~190, `writeFile` ~170, `exists/access` ~110,
`lstat` ~160, `stat` ~75, `realpath` ~115, `open` ~90, `readdir` ~70,
`mkdir` ~70, `rename` ~40, `rm/unlink/rmdir` ~65, `watch` 10, `mkdtemp` 5,
`copyFile` 6, `chmod` 3, `fsync` 1, `symlink` 1, `utimes` 1, `createReadStream` 1.

Reading the consumers that matter for design:

| Consumer | What it needs | Design consequence |
|---|---|---|
| `forme-deploy-runner-fs-adapter` (1,020 lines; **pilot**) | `lstat`, `stat`, `realpath`, `mkdir` (exclusive), `mkdtemp`, `open` with exclusive create and write, `opendir`/read-dir, `rename`, `rm` (recursive), `rmdir`; it already tracks *parent identity* (device+inode) to detect swaps, backup/rollback trees, a lock directory | Needs identity-bearing `stat`, exclusive create, atomic `rename`, recursive remove, durable write. Its hand-written bridge (landing on another branch as this is written, reported by the coordinator; not verified here) is the first thing the generated interface replaces. |
| `forme-source-fs` | `lstat`, `readdir`, `open`+`readFile`, hard `link`, `randomUUID`, `stat` | Directory walk with symlink detection; hard links; `rand`. |
| `forme-emit-fs` | `lstat`, `mkdir`, `realpath`, `rename`, `unlink`, `writeFile`, `randomUUID`, `util.types` | Atomic write by temp-file + rename; path containment checks. |
| `cli-builder` | Declares `capabilities: []` but its docs show `new Parser("./spec.json", process.argv)` reading the spec by path and printing to `process.stdout` | The spec path loader is exactly the lesson's `parseSpec(bytes)` / `loadSpec(resourceId, reader)` example; issue #21007 tracks it. |
| `human-language-data` | `fs:read/list/write` over globs, a cache directory with create/read/list/delete | Scoped, glob-shaped grants on several directories; needs `list`, atomic cache replace. |
| `build-tool` (program) | child processes, fs walking, env, stdout | A *program*: owns its boundary, but its logic should still be unit-testable through ports. |
| `ui-components`, `mosaic-flux-html`, `*-visualizer` programs | `getElementById` (17), `querySelector` (14), `dispatchEvent` (9), `querySelectorAll` (8), `createElement` (4), `textContent`, `style`, `getAttribute`, `classList`, `addEventListener`, `remove` | A small DOM subset is what hand-written (non-React) code uses; §5.9. `ui-components` is React and is a separate case (§7.4). |

---

## 3. The generator

### 3.1 Decision: a TypeScript generator, not a TypeScript emitter in the Rust compiler

**Decision (owner directive: "start much of this in TypeScript"):** write
`@coding-adventures/capability-ts-generator` in TypeScript. It reads
`required_capabilities.json` and emits TypeScript. The Rust
`required-capabilities-compiler` is not extended.

Reasons, weighed honestly:

| | TS generator (chosen) | TS emitter inside the Rust compiler |
|---|---|---|
| Toolchain in CI | Node is already there for every TS package's build | Every TS package build would need a Rust toolchain (or committed binaries) |
| Validating the output | Can run the TypeScript compiler API on its own output (type-check generated files, reject `any`) | Cannot, without shelling out to `tsc` |
| Reuse of repo TS tooling | Can use `ca-capability-analyzer`'s manifest reader and the `pbt` engine to test itself | Cannot |
| Iteration speed | One language for generator, ports, sim and tests | Two languages in one slice |
| Cross-lane consistency | Risk of drift from Rust/Go/Dart generators | Same risk, plus Rust-only coupling |
| Trust root (VER00 §9.4) | Another generator in the root of trust, in a lane with weaker language confinement | A Rust generator is easier to confine |

The last row is the real cost. It is mitigated, not removed, by: determinism
plus a *regeneration-and-compare* freshness check (§3.3); golden tests; a small
generator with no dependencies beyond the manifest reader; and being itself
subject to the host-escape gate (it is split into a library that takes a
`ManifestSource`/`Emitter` port, and a thin program that wires the real
filesystem; §3.5).

### 3.2 Inputs and outputs

Input: `required_capabilities.json` (schema v1, unchanged except the single
reviewed extension in §5.3). Plus a versioned **operation contract**,
`code/specs/schemas/capability_operations.v1.json`, a machine-readable list of
which port operations each `category:action` pair grants. The TS generator
consumes it; other lanes' generators can consume the same file, which is what
keeps the lanes comparable.

Output, per package (names fixed so tooling can find them):

| File | Package kind | Contents |
|---|---|---|
| `src/capabilities.generated.ts` | library | **Types only.** One exported `type` per declared capability binding, built from `@coding-adventures/capability-ports`. No functions, no classes, no constants that carry authority. |
| `src/boundary/bind.generated.ts` | program (entry boundary) | Constructs real handles from `capability-host-node`, scoped to the manifest's declared targets, and exposes one `bindCapabilities(env)` for `main`. |
| `tests/capabilities.generated.test.ts` | both | The generated conformance + failure + hostile-input suite (§8, §9). |
| `capabilities.generated.json` | both | Machine-readable summary: manifest hash, operation contract version, generator version, the declared bindings, and the fault cells the suite exercises. Used by the freshness check and by the assurance report. |

Every generated file starts with a header carrying the manifest SHA-256, the
operation-contract version and the generator version, and the sentence "Generated
from required_capabilities.json. Do not edit."

### 3.3 Checked in, and verified fresh

Generated files are **committed** (reviewers read the short file to audit a
package's effects, VER00 §8.6.1). CI regenerates and compares:

```
build-tool step:  capability-ts-generator --check  <package dir>
  1. regenerate into memory from manifest + operation contract
  2. byte-compare with the committed generated files
  3. fail on any difference, naming the file and the first differing line
  4. fail if a generated file exists with no matching manifest entry
     (an orphan after a capability was removed)
```

The check never trusts the committed copy (VER00 §9.2.1). It runs per package
under the package's `BUILD` as a pre-test step, so a manifest edit that is not
followed by regeneration fails that package's CI only. Changing the manifest,
the operation contract or the generator is a security-sensitive review event
(rule 19).

### 3.4 How this relates to the other lanes, and the process-global backend

* **Go.** `capability-cage` has `WithBackend(b)`, which swaps a **package-level
  default backend** and returns a restore function. That conflicts with VER00
  §8.6.4 ("no shared mutable global state"): two libraries with different
  grants in one process cannot coexist, tests that run in parallel interfere,
  and any code can swap the backend. **The TS lane has no equivalent.** There is
  no module-level backend variable, no `setBackend`, no `configure()`. A
  library function takes its handles as arguments (§4). Two instances with
  different grants are two sets of handle values. The generated suite includes
  an "independent instances" test (§8.4) that fails if any state is shared.
* **Rust.** `required-capabilities-compiler` emits an HTTP client for declared
  domains; the Rust cage generator emits witness tokens (see the lesson and
  VER23a). Neither is touched. The TS lane's operation contract file is the
  proposed shared artifact; porting Rust or Go to it is a later decision for
  those lanes, not a dependency.
* **Dart / others.** Same: they may adopt the schema extension of §5.3 and the
  operation contract when they get there.

### 3.5 Where the generator itself sits

The generator is a *library* (`capability-ts-generator`) taking two ports,
`ManifestSource` (reads a manifest and returns bytes) and `FileEmitter` (writes
named outputs), plus a *program* (`required-capabilities-ts`, under
`code/programs/typescript/`) whose `src/boundary/` wires `capability-host-node`.
The library's own unit tests run against `capability-sim`. This is deliberately
dogfooding: if the lane cannot test its own generator without touching the real
disk, the design is wrong.

---

## 4. Library module versus program module; sealing and attenuation

### 4.1 A library's generated module exports types only

Illustration for a library whose manifest declares `fs:read` and `fs:list` on a
parameter-scoped root (the pilot shape, §5.3):

```ts
// Generated from required_capabilities.json. Do not edit.
// manifest sha256: 5b1e...   operation-contract: 1   generator: 1.0.0
import type { Handle, FsReadOps, FsListOps } from "@coding-adventures/capability-ports";

/** A directory the caller lets this package read and list. Nothing more. */
export type PublicationRoot = Handle<"fs:read+list", FsReadOps & FsListOps>;
```

What the library gets: **types** for what it accepts. What it does not get: any
function it could call without being handed a value, any constructor, any
default. Writing to the root is not expressible because `FsWriteOps` is not in
the type. This is VER00 §8.6.1's "you cannot name what you did not declare",
enforced at compile time; §4.3 covers runtime.

### 4.2 A program's generated module constructs handles at `main`

```ts
// src/boundary/bind.generated.ts  (PROGRAM only; the gate rejects this file in libraries)
import { mintRoot } from "@coding-adventures/capability-host-node";

export function bindCapabilities(args: { publicationRoot: string }) {
  return {
    publicationRoot: mintRoot(args.publicationRoot, { read: true, list: true }),
  } as const;
}
```

`main` calls `bindCapabilities`, passes the handles into the library, and may
**attenuate** first (§4.4). The library never sees a native path string for the
root, only the handle.

### 4.3 Sealing: what TypeScript can and cannot do

VER00 §8.6.4 is explicit that structural typing and a constructible witness
token do not establish authority. In TypeScript:

* `Handle<...>` carries a `unique symbol` brand at the **type** level, so an
  object literal `{ readFile() {...} }` does not satisfy it. That prevents
  accidents, not attacks (a cast defeats it).
* **Runtime seal.** Real and simulated handles are created only by
  `mint()` in `@coding-adventures/capability-bind`, which records each handle
  in a module-private `WeakMap<object, GrantRecord>`. The library-side
  `verify(handle, kind)` (exported from `capability-ports`, read-only) consults
  that map. A forged object is rejected at the library's entry point:
  generated library entry shims call `verify` on every handle argument.
* `mint` is exported from a package that libraries are **not allowed to
  import** (gate rule, §10). In JavaScript any code can import any package it
  can resolve, so this is enforced by the analyzer and by the dependency
  closure check, not by the language. Frozen intrinsics (SES-style
  `lockdown()`) are **not** assumed; therefore patching a prototype before a
  handle is passed could intercept it. This is a stated gap (§13), not a claim.

### 4.4 Attenuation by descriptor, not by path prefix

An `FsDir` handle exposes `dir.sub(name)` (a child directory handle, name is a
single validated component) and `dir.restrict({ read: true })` (drop actions).
Both return new handles whose grant record is the intersection; a handle can
never widen. Internally a handle is a **descriptor** (in the sim: a directory
node; in the Node adapter: a pinned canonical directory plus the identity
captured at mint time). There is no operation taking an absolute path or a
`..` component, so `cache/thumbnails` can never match `cache/thumbnails_x`
by string prefix.

Honest limit of the real backend (`capability-host-node`): Node exposes no
`openat`/`RESOLVE_BENEATH`/directory-fd-relative API. The adapter resolves
each operation against the pinned directory by component-wise `lstat` plus
`O_NOFOLLOW`-style checks and re-verifies directory identity before and after
use. That narrows, but does not close, time-of-check/time-of-use races, and
Windows adds reparse-point, alternate-data-stream, device-name and 8.3 cases
(VER00 §8.6.1). **The real adapter is therefore not a sandbox.** Confinement
evidence comes from the sim's fault plans (they inject exactly these races,
§6) plus VER22 / VER08b for the real process. This spec does not claim OS
confinement.

---

## 5. Interfaces per category

Rules for every port:

* **Consumer-shaped and minimal.** An operation exists because a surveyed
  consumer needs it. Adding one is a reviewed change to the operation contract.
* **Async where the real API is.** Node's `fs/promises`, `fetch`, timers and
  child processes are asynchronous; the ports are `Promise`-returning.
  Synchronous call sites (163 `readFileSync` uses) migrate to async, or, better,
  to taking bytes (`parseSpec(bytes)`) so the library needs no port at all. A
  synchronous `fs:read` variant is deliberately **not** provided in v1 (open
  question Q3).
* **Not native.** No `fs.Stats`, no `fd` integers, no `Buffer`, no `Element`,
  no `ChildProcess` crosses a port. Bytes are `Uint8Array`; times are
  integer milliseconds; names are validated `RelPath` values.
* **Errors are values with a closed vocabulary**, not raw `errno` strings
  (§5.1), so a library's error handling is portable across Node, Windows,
  in-memory and future archive/virtual backends.
* **Every operation takes an optional `AbortSignal`.** Cancellation is part of
  the contract so hang faults (§6) are testable.

### 5.1 `fs`

```ts
export type FsErrorKind =
  | "NotFound" | "PermissionDenied" | "AlreadyExists" | "NoSpace" | "Busy"
  | "IsDirectory" | "NotDirectory" | "NotEmpty" | "TooManyLinks"   // ELOOP
  | "NameTooLong" | "InvalidName" | "CrossDevice" | "Interrupted"
  | "Io" | "Unsupported" | "Aborted";
export class FsError extends Error { readonly kind: FsErrorKind; readonly detail?: string /* native code, advisory */ }

/** One validated path component or a relative multi-component path. Never absolute, never contains "..", NUL, or a drive/ADS marker. */
export type RelPath = string & { readonly __relpath: unique symbol };
export function relPath(s: string): RelPath;   // throws FsError("InvalidName")

export interface FileId { readonly dev: string; readonly ino: string }   // identity, opaque strings

export interface FsStat {
  readonly kind: "file" | "dir" | "symlink" | "other";
  readonly size: bigint; readonly mtimeMs: number; readonly id: FileId; readonly nlink: number;
}

// --- Operation groups; a declared action grants exactly one group -----------------------
export interface FsReadOps {                         // fs:read
  stat(p: RelPath, o?: { follow?: boolean; signal?: AbortSignal }): Promise<FsStat>;  // lstat when follow=false
  readFile(p: RelPath, o?: { maxBytes?: number; signal?: AbortSignal }): Promise<Uint8Array>;
  open(p: RelPath): Promise<FsReadFile>;             // positional reads, close()
  realpath(p: RelPath): Promise<RelPath>;            // stays inside the handle or throws NotFound
  readlink(p: RelPath): Promise<string>;
}
export interface FsListOps  { list(p: RelPath): Promise<ReadonlyArray<{ name: string; kind: FsStat["kind"] }>>; }  // fs:list
export interface FsCreateOps {                       // fs:create (new things only; never overwrites)
  mkdir(p: RelPath): Promise<void>;                  // exclusive
  createFile(p: RelPath): Promise<FsWriteFile>;      // O_EXCL semantics
  mkdtemp(prefix: string): Promise<RelPath>;
  link(from: RelPath, to: RelPath): Promise<void>;   // hard link, same handle only
}
export interface FsWriteOps  {                       // fs:write (existing files and replace)
  openForWrite(p: RelPath, o?: { truncate?: boolean }): Promise<FsWriteFile>;
  replaceFile(p: RelPath, data: Uint8Array): Promise<void>; // temp + fsync + rename, documented-atomic
  rename(from: RelPath, to: RelPath): Promise<void>; // both inside the same handle
}
export interface FsDeleteOps { remove(p: RelPath, o?: { recursive?: boolean }): Promise<void>; } // fs:delete
export interface FsReadFile  { read(into: Uint8Array, position: bigint): Promise<number>; close(): Promise<void>; }
export interface FsWriteFile { write(data: Uint8Array, position?: bigint): Promise<number>; sync(): Promise<void>; close(): Promise<void>; }
```

Notes that matter:

* **Dir-scoped, one handle per grant.** `rename` and `link` take two `RelPath`s
  but within *one* handle, so there is no way to move data between two
  grants. Cross-handle copy is done by the library with a read handle and a
  write handle: authority stays visible.
* **Short writes are real.** `write` returns the number of bytes written;
  libraries must loop. The sim injects short writes (§6) so a library that
  assumes `n === data.length` is caught.
* **No `exists`.** `existsSync` (99 uses) is a time-of-check/time-of-use trap;
  libraries use `stat` and handle `NotFound`. A convenience `statOrNull` lives
  in `capability-ports/helpers` as pure code over `stat`.
* **Windows/POSIX differences are the backend's job**, surfaced as error kinds
  and documented behaviors on the port (§7.1): e.g. `rename` onto an existing
  file replaces on POSIX; on Windows the adapter must implement replace
  semantics or report `Unsupported`, never silently differ (see lessons
  *windows-rename-does-not-replace-an-existing-cache-file* and
  *copyfilesync-with-copyfile-excl-onto-a-directory-throws-eperm-on-windows*).

### 5.2 `time`

```ts
export interface ClockReadOps { nowMs(): number;            // wall clock, integer epoch ms: time:read
                                monotonicMs(): number; }    // never goes backwards in the real backend
export interface ClockSleepOps {                            // time:sleep
  sleep(ms: number, signal?: AbortSignal): Promise<void>;
  schedule(ms: number, fn: () => void): { cancel(): void }; // replaces setTimeout/setInterval
}
```

`new Date()` with no argument and `Date.now()` are reads of the ambient clock;
`new Date(ms)` is pure. Libraries compute with milliseconds and format with
pure code.

### 5.3 Taxonomy gaps found in the survey, and the one schema extension

None of these is decided here. Each is a **D21 review item**: until accepted,
the generator emits an explicit `Unsupported` error for it ("unsupported
operations fail explicitly; do not emit a broader fallback", per the lesson)
and the package uses the nearest existing action, recording the gap in its
manifest justification.

| # | Gap | Where seen | Proposed handling today / proposal to review |
|---|---|---|---|
| G0 | **Parameter-scoped targets.** The pilot's manifest targets are prose ("the explicitly selected publication root"), not globs. VER00 §8.6.4 says a library's manifest declares what it *accepts*, but the schema has no way to say "the scope is supplied by the binding". | `forme-deploy-runner-fs-adapter` | Propose reserved target form `arg:<name>` (e.g. `arg:publicationRoot`), valid for `fs`, `net`, `proc`, `env`, `ui`. Means: the target is whatever handle the consumer binds to parameter `<name>`; the generator emits one parameter per distinct name; the program's manifest/binding supplies the real scope. Requires a schema pattern change and analyzer/runtime-conformance handling of `arg:` (it grants nothing by itself). Slice 0. |
| G1 | `rename` (atomic replace) is neither pure `create` nor `delete` | emit-fs, deploy adapter | Today: requires `fs:write` on the handle and is documented as one operation. Propose a distinct `fs:rename` action if the review wants it separately visible in diffs. |
| G2 | Metadata: `stat`/`lstat`/`realpath`/`readlink` | everywhere | Today: part of `fs:read`. Reasonable; record that `realpath` reveals only names inside the handle. |
| G3 | `symlink` creation | 1 use | Not granted by any existing action; propose `fs:create` includes it only if the review accepts symlink-creation risk, else unsupported. |
| G4 | Recursive remove | deploy adapter, tests | `fs:delete` with `recursive:true`; the target glob must cover the subtree (`dir/**`); propose recursion be visible in the target, not a flag. |
| G5 | `watch` | 10 uses | No action fits (it is a long-lived read plus events). Propose `fs:watch` or model as `fs:read` + `ui:event`-style subscription. Unsupported in v1. |
| G6 | `fsync`/durability, `chmod`, `utimes` | adapter, tests | `sync()` is part of `fs:write`. `chmod`/`utimes` unsupported in v1 (3 and 1 uses). |
| G7 | `mkdtemp` and `os.tmpdir()` | tests, adapter | `mkdtemp(prefix)` is `fs:create` on the handle; there is no `tmpdir()` ambient: the program grants a scratch directory handle. |
| G8 | `process.argv`, `exit`, `cwd` | 25 packages | Not host *effects* a library should have: argv is a parameter, exit code is a return value, `cwd` is an ambient root and is replaced by an explicit directory handle. Document in D21 that these are program-boundary values, not capabilities. |
| G9 | stdout is a TTY / terminal width | CLI help formatting | Add to `stdout` port as `info(): { isTty: boolean; columns?: number }` (read-only, no new category) pending review. |
| G10 | `time:read` monotonic vs wall; timers | 34 / 22 packages | Both under `time:read`/`time:sleep` as in §5.2; D21 prose should state it. |
| G11 | Layout reads, canvas, `requestAnimationFrame` | visualizers | `ui:read` covers DOM state, not layout geometry; a separate `UiMeasure` port is deferred to the UI tier (E6). rAF is `time:sleep`-like (`FrameClock`). Deferred. |
| G12 | `net` HTTP vs raw sockets | 11 fetch users | `net:connect` target is `host:port`; `fetch` is a use of it. The port is HTTP-shaped (§5.7); URL-path scoping is not in the taxonomy. |

### 5.4 `rand`

```ts
export interface EntropyOps { fill(into: Uint8Array): void }   // rand:read — synchronous: it is local entropy
```

`randomUUID`, `Math.random`, `getRandomValues` become pure helpers over `fill`
in `capability-ports/helpers`. A generator seeded from a **caller-supplied
seed** is pure and needs no capability (D21: "seeded randomness is pure
computation"); libraries should prefer taking a seed.

### 5.5 `env`

```ts
export interface EnvReadOps  { get(name: string): string | undefined }            // env:read; handle is scoped to declared names
export interface EnvWriteOps { set(name: string, value: string): void; unset(name: string): void } // env:write
```

Attenuation is by variable name set. A read of an undeclared name returns
`undefined` and records a denied attempt in the sim (§6). `process.env` itself
(a mutable bag of everything) is never exposed.

### 5.6 `stdin` and `stdout`

```ts
export interface StdoutOps { write(data: Uint8Array | string): Promise<void>;   // stdout:write (also stderr; one category)
                             channel: "out" | "err"; info(): { isTty: boolean; columns?: number } }
export interface StdinOps  { read(max: number, signal?: AbortSignal): Promise<Uint8Array | null> } // stdin:read; null = EOF
```

Backpressure and `EPIPE` are real: `write` rejects with `Io` when the reader has
gone. Most libraries should not take a `stdout` handle at all; they return a
value and the program prints it (the 125-package number in §2 is mostly that).

### 5.7 `proc` and `net`

```ts
export interface ProcExecOps {            // proc:exec; the handle is pinned to ONE program (VER00 §8.6.1)
  run(args: ReadonlyArray<string>, o?: { stdin?: Uint8Array; timeoutMs?: number; signal?: AbortSignal; cwd?: FsDirRef }):
      Promise<{ code: number | null; signal: string | null; stdout: Uint8Array; stderr: Uint8Array }>;
}
export interface ProcSignalOps { kill(sig: "TERM" | "KILL"): Promise<void> }  // proc:signal, only for children this handle started

export interface NetConnectOps {          // net:connect; the handle is pinned to one host:port
  http(req: { method: string; path: string; headers?: Readonly<Record<string,string>>; body?: Uint8Array },
       o?: { timeoutMs?: number; signal?: AbortSignal }): Promise<{ status: number; headers: Readonly<Record<string,string>>; body: AsyncIterable<Uint8Array> }>;
  connect(): Promise<NetStream>;          // raw duplex bytes when HTTP is not the shape
}
export interface NetStream { read(max: number): Promise<Uint8Array | null>; write(d: Uint8Array): Promise<number>; close(): Promise<void> }
```

`proc.run` takes **argument arrays**, never a command string, and the real
adapter never goes through a shell (CWE-78). A `ThreadOps` pair
(`spawn(role)`, `post(role, msg)`) is defined in slice 5 with no TS consumer
today.

### 5.8 Per-category summary

| Category:action | Port group | Attenuation | Sim backend |
|---|---|---|---|
| `fs:read/list/create/write/delete` | §5.1 | sub-directory, action subset, read-only file | `SimFs` |
| `time:read` / `time:sleep` | §5.2 | none (not scopable) | `SimClock` |
| `rand:read` | §5.4 | none | `SimEntropy` (seeded) |
| `env:read/write` | §5.5 | name set | `SimEnv` |
| `stdin:read`, `stdout:write` | §5.6 | none | `SimStdio` |
| `proc:exec/signal` | §5.7 | one pinned program | `SimProc` (scripted programs) |
| `net:connect/listen/dns` | §5.7 | one `host:port` | `SimNet` (loopback graph) |
| `thread:spawn/message` | slice 5 | role | `SimWorkers` (deterministic scheduler) |
| `ui:read/write/event` | §5.9 | subtree root | `SimUi` |

### 5.9 `ui` (the DOM), without the DOM

The owner's direction is to wrap DOM elements so they can be simulated. The
`ui` port is a **handle onto a subtree** and a small set of node wrappers. No
`Element`, `Document`, `Event`, `window` or `ownerDocument` ever crosses it.

```ts
export interface UiViewReadOps {                            // ui:read, rooted at the declared subtree
  query(selector: string): UiNode | null;                   // selector subset: #id, .class, tag, [attr], descendant, child
  queryAll(selector: string): ReadonlyArray<UiNode>;
}
export interface UiNode {                                   // a WRAPPER; identity is stable per underlying node
  readonly tag: string;
  text(): string;  attr(name: string): string | null;  hasClass(c: string): boolean;
  children(): ReadonlyArray<UiNode>;                        // never exposes the parent above the view root
}
export interface UiViewWriteOps {                           // ui:write
  create(tag: string): UiNode;  append(parent: UiNode, child: UiNode): void;  remove(n: UiNode): void;
  setText(n: UiNode, t: string): void;  setAttr(n: UiNode, name: string, v: string | null): void;
  toggleClass(n: UiNode, c: string, on: boolean): void;  setStyleProp(n: UiNode, name: string, v: string | null): void;
  dispatch(n: UiNode, ev: { type: string; detail?: unknown; key?: string; bubbles?: boolean }): void; // synthetic = write
}
export interface UiViewEventOps {                           // ui:event
  on(n: UiNode, type: string, h: (ev: UiEvent) => void, o?: { capture?: boolean }): { off(): void };
}
```

The real adapter (`capability-host-node` does not apply; a `capability-host-dom`
package, program-boundary only) keeps a `WeakMap<Element, UiNode>` and maps
operations to DOM calls; the `Element` never leaves it. A node wrapper from a
different view is rejected. Layout geometry is out of scope (G11).

---

## 6. Fault plans for TypeScript

VER00 §6.2 specifies fault plans as data (hand-written in Warrant or generated
by the property engine). The TS lane defines the **runtime representation**
now, and the Warrant syntax compiles to it later (§12).

```ts
export interface FaultPlan { readonly version: 1; readonly seed: string /* decimal bigint */; readonly rules: ReadonlyArray<FaultRule> }

export interface FaultRule {
  readonly id: string;                              // stable, used in reports and as sub-seed salt
  readonly when: Matcher;                           // which operation
  readonly nth?: number | { from: number; to: number };   // 1-based match counter window
  readonly probability?: number;                    // 0..1, drawn from subSeed(seed, id): deterministic
  readonly times?: number | "always";
  readonly do: Fault;
}
export type Matcher =
  | { cap: "fs"; op: string; path?: string /* glob over RelPath */ }
  | { cap: "time"; op: string } | { cap: "net"; op: string; target?: string }
  | { cap: "proc"; op: string; program?: string } | { cap: "ui"; op: string; selector?: string }
  | { cap: "env" | "rand" | "stdio"; op: string };
```

Everything is JSON-serialisable and replayable. A failing run records
`(manifest hash, scenario id, plan JSON, schedule seed)`; the plan is shrunk with
the `pbt` list shrinker (drop rules, lower `nth`, simplify faults) and stored
in the package's regression corpus (`tests/capability-corpus/*.json`), run on
every PR. Randomness is `SplitMix64` from `pbt`/`test-bootstrap`; no
`Math.random` anywhere in the kit.

### 6.1 Fault vocabulary

| Category | Fault | Meaning |
|---|---|---|
| fs | `error(kind)` | Operation fails with `NotFound`, `PermissionDenied`, `AlreadyExists`, `NoSpace`, `Busy`, `IsDirectory`, `NotDirectory`, `NotEmpty`, `TooManyLinks`, `NameTooLong`, `CrossDevice`, `Interrupted`, `Io` |
| fs | `shortWrite(n)` / `shortRead(n)` | Transfers fewer bytes than asked, without error |
| fs | `noSpaceAfter(bytes)` | Disk fills mid-operation; earlier writes persisted |
| fs | `tornRename` | Rename is not atomic: after a crash, both, neither or a partial target exists (profile-dependent) |
| fs | `crashAfter(op)` / `crashBefore(op)` | "Power loss": unsynced data is dropped, operation boundary kept; the test then re-opens the sim and runs the package's recovery path |
| fs | `interpose(after: op, run: mutation)` | **Concurrent modification between check and use.** Deterministically runs a mutation (replace file with a symlink, swap a directory, unlink, grow a file) after the matched operation completes and before the caller's next one |
| fs | `corruptRead(bits)` | Bit-rot on read |
| fs | `latency(ms)` | Virtual time advances; combined with deadlines it surfaces hangs |
| time | `jump(deltaMs)` backward or forward; `stall`; `skewMonotonic` (a buggy monotonic clock) | Expiry and ordering bugs |
| rand | `constantStream(byte)`, `exhaust` | Tests for "random" values assumed unique |
| env | `missing`, `empty`, `huge`, `malformedUtf8` (lone surrogates) | |
| stdio | `epipe`, `shortWrite(n)`, `eofImmediate`, `partialLine` | |
| proc | `kill(sig)`, `exit(code)`, `timeout`, `stderrFlood(bytes)`, `notFound` | |
| net | `reset`, `partialResponse(bytes)`, `latency(ms)`, `dnsFail`, `refused`, `slowBody(bytesPerMs)`, `status(code)` | |
| ui | `missingElement(selector)`, `detach(node)`, `eventStorm(type, n)`, `eventReorder`, `handlerThrows`, `staleNode` (node removed while a reference is held) | |

### 6.2 Determinism and the scheduler

All sim operations complete through a single **deterministic scheduler**
(`SimScheduler`): each port call is a yield point; the order in which pending
operations resume is chosen from the run's schedule seed. This is what makes
interleavings (two publishes racing) explorable and replayable rather than
accidental. Virtual time advances only by the scheduler or an explicit
`clock.advance`. Real timers and real I/O are never used inside a sim run.

---

## 7. The simulated host (test-only)

Packages (all new, all under `code/packages/typescript/`):

| Package | Role | Ships? |
|---|---|---|
| `capability-ports` | Types of §5 plus pure helpers (`statOrNull`, `randomUUID` over `fill`, `relPath`) and read-only `verify` | Yes (types and pure code; zero host access) |
| `capability-bind` | `mint`, `attenuate`, grant records, the seal `WeakMap`, shared path/descriptor semantics | Programs and the sim only; **banned from libraries** |
| `capability-host-node` | Real adapters over `node:*` | Programs' `src/boundary/` only |
| `capability-host-dom` | Real `ui` adapter | Programs' `src/boundary/` only |
| `capability-sim` | In-memory implementations of every port, `SimScheduler`, fault-plan engine | **Never** (test-only) |
| `capability-testkit` | Generated-suite runtime: matrix runner, verdicts, hostile generators, negative-control library, fuzz/pbt adapters | **Never** (test-only) |
| `capability-ts-generator` (+ program `required-capabilities-ts`) | §3 | Build tool only |

For incrementality, slice 1 creates only what it needs and may start with
`capability-ports`, `capability-bind`, `capability-sim` and the generator in
minimal form; package names are fixed now so later slices add files, not
renames.

### 7.1 `SimFs`: POSIX-ish semantics with profiles

An in-memory tree of inodes: directories (name → inode), regular files
(bytes + mtime + `nlink`), symlinks (target string). Operations are the §5.1
port; every operation is recorded in an **operation log** (`{ op, resolved
target, handle grant, outcome }`) used by the authority-escape verdict (§8.2).

Profiles select which real-world differences matter, because the package must
behave on all CI hosts:

| Behaviour | `posix` | `windows` | `macos` |
|---|---|---|---|
| Case sensitivity | sensitive | insensitive, case-preserving | insensitive by default |
| Unicode normalisation of names | none | none (UTF-16 as stored) | normalisation-insensitive lookup |
| Reserved/invalid names | NUL and `/` | `CON`, `NUL`, `COM1`…, trailing dot/space, `<>:"|?*`, `:` (alternate data stream) → `InvalidName` | `:` shown as `/` |
| Rename onto an existing file | replaces | fails or needs replace semantics; open handles block it (`Busy`) | replaces |
| Delete/rename of an **open** file | allowed (unlinked inode lives on) | `Busy` | allowed |
| Delete a directory containing an open file | allowed | `Busy` | allowed |
| Symlinks | any | creation requires privilege (`PermissionDenied` unless the profile flag `symlinks: true`); junctions listed as `other` | any |
| Path under a regular file | `NotDirectory` | `NotFound` (see lesson *on-windows-a-path-under-a-regular-file-is-notfound-not-enotdir*) | `NotDirectory` |
| Name/path length | 255 per name | 255 per name, long-path flag | 255 per name |
| Permission bits | modelled (owner r/w/x) | read-only attribute only | modelled |

Further model elements: symlink resolution with the 40-hop `TooManyLinks`
limit; hard links and `nlink`; durability (`sync()` marks bytes durable, `crash()`
discards the rest, per fault `crashAfter`); a capacity limit (`NoSpace`);
file-descriptor limit (`Io`/`NoSpace`-like `TooManyOpen` mapped to `Io`); and a
`strict` mode that fails the test if a handle is not closed (leak verdict).
It does **not** model: ACLs and DACL inheritance, 8.3 short names, sparse files,
mmap, extended attributes, real I/O timing, ENOENT-vs-EACCES disclosure order
under unusual permissions. Those are listed in §13.

### 7.2 Other sim backends

`SimClock` (virtual wall and monotonic time, advanced by the scheduler or
`advance(ms)`, with `jump()`); `SimEntropy` (SplitMix64 from the run seed);
`SimEnv` (a `Map`); `SimStdio` (captured output with `epipe` option, scripted
stdin); `SimNet` (named hosts in an in-process loopback graph; handlers are
async functions; latency, partitions, resets); `SimProc` (programs are async
functions registered by pinned name; no real process is ever started);
`SimWorkers` (slice 5). Each exposes an `observed()` log the verdicts read.

### 7.3 `SimUi`: start with a TypeScript implementation, not dom-core over WebAssembly

VER00 §6.5 says the simulated host backs `ui` with `dom-core` exposed through
WebAssembly. Honest assessment of that path today:

| Question | Finding |
|---|---|
| Does `dom-core` have what `ui` needs? | `code/packages/rust/dom-core` is ~180 lines: an immutable-ish node tree (elements, text, comments, processing instructions, attributes). It has **no** events, no selector engine, no style/class API, no mutation observers. Everything §5.9 needs beyond the tree is new work in Rust. |
| Is there a TypeScript or wasm binding? | No. The repo has a `wasm-runtime` TypeScript package, but a Rust-to-wasm build step in every TS package's CI is new infrastructure. |
| Cost of getting there | Extend `dom-core` (events with capture/bubble, selector subset, class/style), add a wasm build target and a binding, add a TS loader, and add the toolchain to TS CI. Several PRs, none of which exercise a single consumer. |

**Recommendation: ship a small TypeScript `SimUi` first, behind the `ui`
contract, and migrate to dom-core-over-wasm when it can pass the same tests.**

| | TS interim `SimUi` (recommended first) | dom-core over wasm first |
|---|---|---|
| Time to first consumer (a visualizer or `mosaic-flux-html`) | one slice | many slices of infrastructure first |
| Fidelity | Only the §5.9 subset; behaviors written by us | Same subset once dom-core grows it; nothing is "closer to a browser" because dom-core is not a browser either |
| Divergence risk | Two DOM implementations (TS and Rust) | One |
| Reversibility | Consumers depend only on the `ui` port; swapping the backend changes no library | Same |
| Cost if wasm slips | None | The whole UI migration waits |

The divergence risk is controlled by a **shared conformance vector set**
(`code/specs/schemas/ui-conformance-v1.json`: operations + expected
observations for selectors, event order, removal during dispatch, handler
errors) that both backends must pass, plus differential testing between them
once both exist. Neither replaces the UI tier (E6): layout, real input and
rendering still need a real browser (VER00 §6.5). Everything in the spec about
`ui` is therefore "logic against a simulated view", not "this works in a
browser".

### 7.4 React and web components

`ui-components` (and similar) renders through `react-dom`, which owns the DOM.
Their DOM access is the framework's, not the package's own `document.*` calls,
so the `ui` port does not apply to JSX. Plan: (a) hooks and logic move out into
pure functions or reducers tested directly (already the common shape);
(b) rendering is tested with React's server renderer (`react-dom/server`) or
`react-test-renderer`-style output where assertions are structural; (c) the
remaining interaction tests move to the UI tier (E6) rather than keeping
`jsdom`. Where a package really needs a DOM under React, it stays an explicit,
listed exception on the ratchet until that decision (Q5) is made. This is
the least settled part of the plan and is stated as such.

### 7.5 Making sure the simulated host cannot ship

Defense in depth (none individually sufficient):

1. **Package metadata.** `capability-sim` and `capability-testkit` carry
   `"codingAdventures": { "testOnly": true }` in `package.json`. The
   dependency-policy script (`third_party_dependency_policy.py`) and the build
   tool treat a `testOnly` package listed under `dependencies` or
   `peerDependencies` (instead of `devDependencies`) as an error.
2. **Import gate.** The analyzer (§10) rejects any import of a `testOnly`
   package, and of `capability-bind`/`capability-host-*`, from files that are
   not under `tests/` (for the first) or not under `src/boundary/` (for the
   host adapters).
3. **Transitive closure.** The check walks the dependency closure of every
   library: a library depending on a package whose `src/` imports
   `capability-sim` fails.
4. **Artifact check.** Both `capability-sim` and `capability-testkit` embed a
   canary string (`CAPABILITY_SIM_CANARY_7f3a`) in their built output; the
   release step greps the published tarball/bundle for it (VER08 reachability
   check). Negative control: a deliberately leaking fixture package must fail.
5. **No runtime switch.** There is no environment variable, global or option
   that selects the sim; it is chosen only by what a test passes in.

---

## 8. Generated test suites

### 8.1 What the author writes and what is generated

The author supplies **one small file**, `tests/capability-scenarios.ts`, that
describes how to drive the package's public API. Everything else is generated.

```ts
// Hand-written. Typed by the generated module, so a scenario can only construct
// handles the manifest declares.
import { scenarios } from "@coding-adventures/capability-testkit";
import { publish, inspect } from "../src/index.js";
import type { Caps } from "./capabilities.generated.js";   // generated alias: the bag of declared handles

export default scenarios<Caps>({
  // 1. Build a populated starting world for a run. Receives a fresh SimHost per cell.
  setup: async (host) => { /* write files into host.fs "publicationRoot" */ return { before: snapshotOf(host) }; },
  // 2. One or more drives of the public API. Each is a named operation using the injected handles.
  operations: {
    publish: async (caps, fx) => publish(caps.publicationRoot, fx.bundle),
    inspect: async (caps)     => inspect(caps.publicationRoot),
  },
  // 3. The contract's typed failures: errors that are a documented outcome, not a bug.
  expectedErrors: (e) => e instanceof FilesystemPublishError,
  // 4. Postconditions that must hold after EVERY run, faulted or not.
  invariants: [
    (after, fx, outcome) => outcome.ok ? after.equalsBundle(fx.bundle) : after.isOldOrNew(fx.before, fx.bundle),
  ],
});
```

* **Fully generated**: the fault matrix (which operations × which faults apply,
  from the declared actions), the runner, the independent-instances test, the
  authority-escape check, the hostile-input corpus per declared category, the
  leak/hang checks, fuzz target wiring, the corpus replay, and the report.
* **Hand-written (small)**: `setup`, `operations`, `expectedErrors`,
  `invariants`. Missing `invariants` is allowed but reported as
  `UNSPECIFIED`, never as pass.

### 8.2 The matrix and the verdicts

For each declared capability, the generator knows which port operations
exist (the operation contract) and therefore which fault cells apply. The
suite runs, for each `operation × (operation-in-port, fault)` cell, with seeds
from the run seed:

```
cell = (operation, matcher, fault, nth)
  1. build a fresh SimHost (profile: posix, windows and macos for fs)
  2. install the fault plan with ONE rule
  3. run the operation under SimScheduler with a virtual deadline
  4. read: outcome, thrown error, op log, open-handle table, final state
  5. judge
```

| Verdict | Meaning | Registered failure id (extends TF01a registry) |
|---|---|---|
| `PASS` | Outcome is a documented success, or an `expectedErrors` error; all invariants hold; no escape, leak or hang | — |
| `FAIL: unhandled` | A non-contract error escaped (a raw `TypeError`, an `FsError` the package should have mapped) | `cap-unhandled-error` |
| `FAIL: invariant` | A hand-written invariant is false after the run | `cap-invariant` |
| `FAIL: escape` | The op log shows access outside the declared scope or an undeclared operation (e.g. a sibling of the granted root, a `write` through a read handle) | `cap-escape` |
| `FAIL: hang` | No completion by the virtual deadline, or only after the abort signal | `cap-hang` |
| `FAIL: leak` | A handle was left open or a spawned process/timer outlived the run | `cap-leak` |
| `FAIL: silent-success` | The run reported success but a fault that must surface (short write, `NoSpace`) was swallowed; checked by the generated "success implies the observable result matches" probe where the scenario declares one | `cap-silent-success` |
| `UNEXERCISED` | The rule never matched: the scenario does not reach that operation. **Not a pass.** The suite fails when the unexercised ratio exceeds the package's recorded threshold | `cap-unexercised` |
| `UNSPECIFIED` | No invariant declared for the operation | reported, non-fatal at first, ratcheted |

### 8.3 Hostile inputs per category

Generated corpora (deterministic lists plus the fuzz mutators), fed through the
scenario's operations wherever an input is a path, a name, a byte string or a
selector. For `fs`:

`..` and `../..`; absolute POSIX and Windows paths; `C:\`, `\\?\`, `\\server\share`;
a component containing NUL; names at 254/255/256 bytes and paths of 4 KiB/32 KiB;
`CON`, `NUL`, `COM1`, trailing dot and space; `:stream` alternate streams;
symlink loops and links to `/`; a link planted by `interpose` between check
and use; Unicode in NFC and NFD and with combining marks, RTL overrides and
zero-width joiners; lone surrogates; case variants (`File` vs `file`); a
multi-gigabyte file (sparse in the sim, so no real memory); files that grow or
shrink mid-read; directories with 100,000 entries; files with `\r\n`, no
trailing newline, a BOM, truncated UTF-8. For `env`: names with `=` and NUL,
empty and enormous values, invalid UTF-8. For `net`: oversized headers, response
without a status line, chunk boundaries inside a header, gzip bombs by
declared length. For `proc`: arguments starting with `-`, containing `;`,
newline, NUL, or equal to `--`. For `ui`: selectors with unbalanced brackets,
very deep trees (stack depth), 10,000-node lists, attributes containing markup,
event handlers that throw or remove their own node.

### 8.4 The generated cross-cutting tests

* **Independent instances.** Two instances of the package built with different
  grants run concurrently; the suite checks neither can observe or affect the
  other's root and that no module-level state leaked (the property the Go
  `WithBackend` design cannot satisfy).
* **Scope widening.** `restrict` and `sub` attempts to widen fail; handles from
  one sim host are rejected by another.
* **No ambient access.** Every host global the package could reach (§10's list)
  is **replaced with a tripwire** for the duration of the run (a Proxy that
  throws and logs), so that a library that accidentally calls `Date.now()`
  fails the cell, independently of the static analyzer. The tripwire is
  best-effort and is listed as a limit in §13: code that captured the real
  reference at import time is not caught.
* **Determinism.** Each cell is run twice with the same seeds; outcomes and op
  logs must be identical.

### 8.5 Fuzzing and property tests

* `capability-testkit` provides a **byte-driven scenario decoder**: a byte
  string decodes to (operation sequence, one fault plan, schedule seed). That
  turns the coverage-guided `fuzz` engine's byte mutators into a search over
  fault plans and operation orders, and every crash record is a replayable plan.
  The exact target signature of VER06b is confirmed in slice 4; this spec does
  not assume it beyond "bytes in, verdict out, crash id on failure".
* `pbt` properties: generated plans and operation sequences with
  integrated shrinking (`shrinkList`) toward a minimal plan. Standard
  properties: invariants hold under any plan; replay is deterministic; the
  grant is never exceeded.
* Budgets: a PR smoke budget per package (seconds, seeded from the commit) and
  a nightly long run; crashes go to the corpus.

### 8.6 Negative controls: the gate has to be seen to fail

`capability-testkit` ships **bug seeds**: a tiny reference library
(`atomic-publish`: write temp, fsync, rename over target, remove backup) plus a
list of deliberate defects. The kit's own CI runs the generated suite against
each defective variant and requires the named verdict:

| Seeded bug | Must be caught as |
|---|---|
| `rename` replaced by "remove target, then rename" | `FAIL: invariant` under `crashAfter(remove)` (target neither old nor new) |
| Write loop assumes `n === data.length` | `FAIL: silent-success` or `invariant` under `shortWrite` |
| `ENOSPC` caught and ignored | `FAIL: silent-success` under `noSpaceAfter` |
| `join(root, name)` without `..` check | `FAIL: escape` on the hostile `..` corpus |
| Check `lstat` then `open` by name | `FAIL: invariant` or `escape` under `interpose(replace with symlink)` |
| Reads `Date.now()` directly | tripwire cell failure |
| Forgets to close a handle on error | `FAIL: leak` |
| Retries forever on `Busy` | `FAIL: hang` |
| Module-level cache of the root handle | independent-instances failure |

A slice is not complete unless every seeded bug for the categories it adds is
caught, and an additional "the matrix passes on the correct reference" control
shows the suite does not simply fail everything. The pilot adds a **mutation
smoke** in its own CI: re-introduce one of the above defects into a copy of the
adapter and require a red run.

---

## 9. What a package gets, end to end (the pilot)

`forme-deploy-runner-fs-adapter` declares `fs:read/list/create/write/delete`
on the publication root and its sibling transaction trees. After migration:

1. Manifest targets become `arg:publicationRoot` (and `arg:transactionRoot` if
   the sibling trees need their own handle rather than a parent: the adapter
   today derives them from the root's parent, which the descriptor model must
   replace with an explicit second handle; this is a design question for the
   pilot slice, Q4).
2. The generator emits `capabilities.generated.ts` (types for those handles),
   `bind.generated.ts` for the entry point and the generated suite.
3. `src/index.ts` stops importing `node:fs/promises` and `node:path`; it uses
   the handles. The adapter's own parent-identity tracking becomes `FileId`
   comparison through `stat`.
4. The existing tests keep running; new generated cells run alongside. The hand
   written scenario file is about 40 lines.
5. The program that composes it (`bind.generated.ts` in the program's
   `src/boundary/`) constructs the real handle.

---

## 10. The analyzer and the gate

### 10.1 What is rejected in library `src/`

Reuse `ca-capability-analyzer` (it already detects ambient fs/net/process/env/
time/random/ffi and CWE patterns, and has `--strict` manifest cross-check).
Add a **host-escape** rule set, enforced for every non-boundary file:

| Class | Rejected constructs |
|---|---|
| Imports (static and `import()` with literal or non-literal specifier, `require`) | `node:fs`, `fs`, `fs/promises`, `node:child_process`, `node:os`, `node:net`, `node:http(s)`, `node:dgram`, `node:dns`, `node:tls`, `node:worker_threads`, `node:readline`, `node:cluster`, `node:vm`, `node:module`, and `node:crypto` members `randomBytes`, `randomUUID`, `randomInt`, `getRandomValues`, `webcrypto` (hashing members remain allowed); `capability-sim`, `capability-testkit`, `capability-bind`, `capability-host-*` |
| Globals | `process` (any member except types), `Date.now`, `new Date()` with no args, `performance.now`, `Math.random`, `setTimeout`, `setInterval`, `setImmediate`, `fetch`, `XMLHttpRequest`, `WebSocket`, `document`, `window`, `navigator`, `localStorage`, `location`, `console` (use a stdout port or return values) |
| Aliasing | `globalThis[...]`, `Function(...)`, `eval`, `new Function`, `import.meta.url`-based file access, destructuring of a rejected global into another name |
| Unresolved | Dynamic specifiers the analyzer cannot resolve, computed access on `globalThis`/`process`, and any construct it cannot classify, are reported as `UNRESOLVED`, which **fails** (not a clean pass) |

Boundary files are `src/boundary/**` in programs and the `bin/` entry of a
tool; a *library* has none, so a library with a boundary directory fails.
Types and `import type` of the above are not violations.

### 10.2 The ratchet

* A committed baseline `code/specs/data/ts-host-api-baseline.json` maps
  `package → { violationKind → count }`, generated by the analyzer's
  `--inventory` mode (new, slice 1c) so the numbers in §2 become reproducible.
* CI rule: for every package the current counts must be **less than or equal
  to** the baseline per kind; a new package must start at zero; a changed
  baseline is only accepted when every entry decreased or was removed (the
  check diffs the baseline against `origin/main`).
* No inline "exempt" comments. An unavoidable exception is a baseline entry
  with an issue link and an owner decision (Q5), visible in the inventory.
* The inventory report (not yet enforcing) can land immediately after slice 1,
  because it changes no package; enforcement is slice 7.
* Packages with a nonempty manifest are cross-checked by `--strict` as today;
  the new rule set adds to it, it does not replace manifest comparison.

---

## 11. Rollout: small independent slices

Each slice is one PR (occasionally two), is useful alone, and **does not touch
packages that have not opted in**. None blocks the Vitest-exit waves: those
continue to migrate packages as they are, and a package that later adopts
generated ports simply changes its imports in its own slice. If the pilot's
bridge branch is still in flight when slice 1 is ready, slice 1 lands without
touching the pilot, and the pilot adoption (1b) follows when it merges.

| Slice | Delivers | Useful alone because | Depends on |
|---|---|---|---|
| **0** | D21 review PR: parameter-scoped target `arg:<name>` (G0); schema pattern + analyzer note; the gaps G1–G12 each get a decision or an explicit "unsupported in v1"; `capability_operations.v1.json` for `fs` and `time` only | Unblocks generation; reviewable on its own | this spec |
| **1a** | `capability-ports` (fs + time types and pure helpers), `capability-bind` (mint/attenuate/seal, `fs` only), `capability-ts-generator` v0 (emits **fs types only**, `--check` freshness), golden tests | A reviewed, deterministic generator and ports, no consumer yet | 0 |
| **1b** | `capability-sim`: `SimFs` (posix profile), `SimScheduler`, fault-plan engine with `error`, `shortWrite`, `noSpaceAfter`, `crashAfter`; self-tests incl. the seeded-bug reference library for these faults | A test-only in-memory fs and fault plans usable by anyone, by hand | 1a |
| **1c** | **Pilot adoption** in `forme-deploy-runner-fs-adapter`: manifest `arg:` targets, generated types, adapter uses handles, `capability-host-node` (fs only) in the program boundary, ~10 hand-written fault tests; analyzer `--inventory` report-only | First real consumer; replaces the hand-written bridge | 1a, 1b; the fs-port branch merged |
| **2** | `SimClock`, `SimEntropy`, `SimEnv`, `SimStdio` plus their generated types and host-node adapters; second consumer (`forme-emit-fs` or `forme-source-fs`: `randomUUID`, atomic writes) | Closes the "rand, time, env, stdio" categories | 1a |
| **3** | **Generated failure suite** for the pilot: scenario format, matrix runner, verdicts, `interpose` fault, leak/hang/escape checks, independent-instances test, tripwires; negative controls for slice 1–2 bugs | The headline feature; pilot gains generated cells | 1c |
| **4** | **Fuzz and hostile inputs**: hostile corpora (§8.3), byte-driven scenario decoder on `fuzz`, pbt properties with shrinking, regression corpus replay in CI; nightly budget | Finds what hand-listed faults miss | 3 |
| **5** | Remaining categories: `SimNet`, `SimProc`, `SimWorkers`; generated types, hosts, faults, hostile corpora for each; Windows and macOS `SimFs` profiles if not already earlier | Covers `cli`-style and network packages | 2, 3 |
| **6** | **`ui`**: port and TS `SimUi`; `capability-host-dom`; `ui-conformance-v1.json`; one program (a visualizer) and `mosaic-flux-html` migrated off jsdom; React guidance (§7.4) | Lets DOM packages leave jsdom; no wasm needed | 2 |
| **7** | **Gate enforcement**: host-escape rule set blocking in CI for opted-in packages; ratchet baseline enforced; `testOnly` metadata and artifact canary check | Prevents regression; turns the inventory into policy | 1c |
| **8…** | **Migration waves**, one PR per package, ordered by cost/benefit: (i) stdout-only packages (return values instead of printing); (ii) read-only fs consumers (`cli-builder` spec loader, grammar loaders); (iii) read/write fs and process packages; (iv) DOM packages after slice 6. Each wave also removes Vitest where the package is still on it | Per-package, reversible | relevant slice |
| **9 (optional)** | `dom-core` over wasm as a second `ui` backend; differential test against `SimUi` | Retires the TS DOM if wasm path proves out | 6 |

Slice 0 and 1a can start immediately and in parallel with everything else.
The inventory in 1c and the gate in 7 can be reordered if the owner prefers
visibility earlier (the inventory is cheap and risk-free).

---

## 12. Where Warrant fits (not a Warrant port design)

The owner also asked about a Warrant port for TypeScript. A TS Warrant
compiler exists (`code/packages/typescript/warrant-compiler`, VER04g, the **v0
surface**: models, examples, universally quantified claims compiled to unit
and property tests). The Rust lane has the v1 features (opaque types, `refines`
and `machine`, bits, floats, collections, recursive types, stateful objects:
VER04j to VER04y). Note: `test-bootstrap` also has `src/warrant.ts`; which of
the two is canonical for new work is not settled here (Q6).

Where Warrant would appear in this lane, in the order it becomes useful:

1. **Fault plans** (VER00 §6.2 already writes them in Warrant). A parser for
   the `fault plan ... : after X : fs.error(...)` form compiling to the JSON
   `FaultPlan` of §6. This needs only parsing, not the type-system features.
2. **Invariants as claims.** The hand-written TS `invariants` in §8.1 become
   claims about observation models: "after `publish` the tree is old or new".
   VER04f (claims to properties) already turns claims into property tests; the
   generated suite would run them against sim observations.
3. **Capability contracts.** The properties of §5 ports (error vocabulary,
   `rename` atomicity, handle monotonicity) as a Warrant module that is both
   documentation and the contract test every backend (sim, host-node, a future
   archive backend) must pass.
4. **Protocols and crash-consistency.** Handle lifecycles (open, read, close;
   use-after-close is an error) and transactions (the publish protocol refines
   an atomic-replace machine).

TS Warrant v1 features the capability lane needs, **each its own slice, none
blocking slices 0 to 8 above** (the lane works with TS-native invariants first
and swaps in claims as the features land):

| Order | Feature (spec) | Why the capability lane needs it |
|---|---|---|
| W1 | Collections and generics (VER04o) | Fault-plan lists, fs snapshots (map from path to bytes), operation logs. First, because every other use needs it. |
| W2 | Opaque types (VER04n) | `RelPath` (validated), `FileId`, sealed `Handle`s: the type-level counterpart of §4.3. |
| W3 | Text (VER04l) | Path and name claims: normalisation, length, forbidden characters, the hostile-path predicates of §8.3. |
| W4 | Stateful objects (VER04m) | Handle lifecycles and the `SimFs` model as an explicit state machine in claims. |
| W5 | Recursive types (VER04s) | `UiNode` trees for `ui` claims. |
| W6 | `machine` and `refines` (VER04y) | Crash-consistency: "the publish protocol refines atomic-replace" under `crashAfter`. |
| — | Floats (VER04p), bits (VER04w) | Not needed by this lane. |

Each Warrant slice is a separate PR in the Warrant track; this spec only asks
that they be ordered as above if the capability lane is the driver.

---

## 13. What is NOT proven (coverage honesty, CLAUDE.md rule 19)

* **No confinement claim.** Generated types stop *accidents* at compile time;
  the runtime seal stops *forged handle objects*; neither stops code that
  imports a host module directly, patches a prototype before a handle is
  passed, or abuses `eval`. Node has no SES `lockdown()` here and no
  `openat`-relative API; `capability-host-node`'s directory attenuation is
  best effort and carries TOCTOU windows. Confinement evidence must come from
  VER22/VER08b-style observed runs, which exist for Rust only today.
* **The analyzer is lexical.** `ca-capability-analyzer` and the §10 additions
  can be evaded by aliasing, dynamic dispatch and generated code. An
  `UNRESOLVED` result fails, but the absence of findings is not a proof.
* **Tripwires are best-effort.** A reference captured at module load before the
  tripwire is installed is invisible to them.
* **The sim is a model.** `SimFs` covers the behaviors listed in §7.1 and
  omits those listed there. A test that passes in the sim has not been shown to
  pass on every real filesystem (NFS, FAT, case-folding mounts, Windows
  ACLs). Real adapters need their own contract tests on Linux, macOS and
  Windows CI (the repo's Windows lessons are the checklist); sim and adapter
  must pass the *same* contract suite or the sim is not evidence.
* **Faults are the faults we thought of.** The matrix measures resilience to
  the listed vocabulary and the fuzz-decoded plans, not to every real failure.
  `UNEXERCISED` cells are reported precisely because scenarios may not reach
  all code.
* **Invariants are only as good as the author's.** The generated suite catches
  crashes, leaks, hangs, escapes and *stated* invariants. A package with weak
  invariants gets weak evidence; `UNSPECIFIED` is surfaced, not hidden.
* **`SimUi` is not a browser.** Layout, real focus, IME, real event timing and
  rendering are out of scope (E6). `SimUi` and dom-core may diverge until the
  conformance vectors cover enough.
* **Counts in §2 are heuristic** and the 118/123 and 35/43 discrepancy is a
  counting-method difference not yet reconciled.
* **The pilot's in-flight bridge was not inspected** (it was not on `origin`
  when this was written); §9 describes the target, not the current diff.
* **Generated code is in the trust root** (VER00 §9.4) in a lane with weaker
  language confinement than Rust; the freshness check mitigates drift, not a
  compromised generator.

---

## 14. Open questions and decisions needed from the owner

Decisions (short):

1. **Q1.** Approve the `arg:<name>` parameter-target form (G0) as the way a
   library declares what it accepts. Alternative: keep prose targets and bind
   by a sidecar file (weaker: the manifest stops being the single source).
2. **Q2.** Approve **TS interim `SimUi` first, dom-core-over-wasm later** (§7.3).
3. **Q3.** Async-only ports in v1 (no synchronous `fs:read`), with sync call
   sites moving to async or to byte-taking APIs? A sync variant is cheap to add
   later for program startup code only.
4. **Q4.** Pilot shape: does `forme-deploy-runner-fs-adapter` take two explicit
   handles (publication root, transaction root) instead of deriving siblings
   from the parent? The adapter's current design assumes parent access, which
   the descriptor model forbids.
5. **Q5.** React/`ui-components` and other framework-owned DOM: accept
   documented exceptions on the ratchet until slice 6 guidance, or require a
   specific replacement (SSR assertions plus E6)?
6. **Q6.** Which TypeScript Warrant implementation is the base for the W-slices
   (`warrant-compiler` package or `test-bootstrap/src/warrant.ts`)?
7. **Q7.** `fs:rename`, `fs:watch` and symlink creation as new D21 actions
   (G1, G3, G5), or keep them folded and unsupported?

Open technical questions, resolved in the named slice: fuzz target signature
(slice 4); whether stdout `info()` belongs in the port (G9, slice 2); which
second consumer proves the design (slice 2); how the program boundary gets a
manifest-derived scope for `net`/`proc` (slice 5); whether the Windows `SimFs`
profile needs reparse-point modelling beyond junction listing (slice 5).

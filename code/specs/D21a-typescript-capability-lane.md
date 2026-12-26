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

**Status:** Specification only (revised after security review; see §15 for the finding-by-finding change log). No code ships with this document. Numbers in
section 2 were measured with `grep` over `src/` trees on the commit this branch
is based on; they are inventory estimates, not analyzer output (see §13).

**Revised 2026-12-25 (§15.1):** the `ui` interface and its simulation are
[BR04](BR04-repo-owned-dom.md)'s `DomPort`. The `SimUi` design this document
carried is superseded.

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
the real thing. (For the DOM, both the interface and the simulation are BR04's
`DomPort`; §5.9.)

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
| `dom-core` | Rust/C/C++ tree model, **no TypeScript or wasm binding**, ~180 lines in Rust | A later DOM backend behind `DomPort` (BR04 C6); see §7.3 |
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
 @coding-adventures/capability-ports     (types + pure helpers; zero host access, no registry)
 @coding-adventures/capability-registry  (the ONE owner of verify + the seal; mint is internal, see §4.3)

   LIBRARY src/  ── receives handles as arguments ──►  never imports a host API,
                    imports only `verify` (read-only) from capability-registry

   TEST ─────────────────────────────┐        PROGRAM main ─────────────────┐
   imports                           ▼        imports                       ▼
   @coding-adventures/capability-sim  (test-only: in-memory fs, clock, rand,   capability-host-node
                                       env, stdio, net, proc; fault plans)  (node:fs etc.; real handles)
   @coding-adventures/capability-testkit (matrix runner, hostile generators)
```

The same library code runs against both columns. The only difference is which
backend the **entry point or test** hands it.

The DOM is the one category whose interface and fakes are not in these two
columns: they are `@coding-adventures/dom-port` (BR04, §5.9).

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
| `src/capabilities.generated.ts` | library | **Types only.** One exported `type` per declared capability binding, built from `@coding-adventures/capability-ports`. No functions, no classes, no constants. |
| `src/capabilities.guard.generated.ts` | library | `guardCapabilities(args)`: calls the read-only `verify` of `capability-registry` on each handle argument and returns the checked, typed bag. Holds no authority: it cannot mint (§4.1, §4.3). |
| `src/boundary/bind.generated.ts` | program (entry boundary) | Embeds the **concrete targets of the program's own manifest**, constructs real handles from `capability-host-node` strictly within them, and exposes one `bindCapabilities(...)` for `main` that accepts no free path string (§4.2). |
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

### 4.1 A library's generated module: types for the contract, a guard for the check

Illustration for a library whose manifest declares `fs:read` and `fs:list` on a
parameter-scoped root (the pilot shape, §5.3):

```ts
// src/capabilities.generated.ts -- Generated from required_capabilities.json. Do not edit.
// manifest sha256: 5b1e...   operation-contract: 1   generator: 1.0.0
import type { Handle, FsReadOps, FsListOps } from "@coding-adventures/capability-ports";
export type PublicationRoot = Handle<"fs:read+list", FsReadOps & FsListOps>;
export type Caps = { readonly publicationRoot: PublicationRoot };

// src/capabilities.guard.generated.ts
import { verify } from "@coding-adventures/capability-registry";   // read-only; cannot mint
export function guardCapabilities(c: Caps): Caps { /* verifyExact(c.publicationRoot, ["read","list"]) or throw */ return c; }
```

**Resolving "types only" versus "entry shims call verify" (a contradiction in
the first draft).** There are two generated library files with a precise rule:
`capabilities.generated.ts` contains **only types** (no value exports at all);
`capabilities.guard.generated.ts` contains **one function per package** that
calls the registry's *read-only* `verify`. "Holds no authority" means exactly
this: nothing a library may import can create, widen or recover a handle.
`verify(handle, kind)` returns a frozen **grant record**; the guard then requires the record's action set to **equal** the library's declared set for that arg (`verifyExact`: neither fewer nor more; "at least" is never accepted, so a handle that also carries write or delete is rejected by a read-only library); the guard (and any library code)
uses only that record, never properties read off the handle object itself.
The generated *types* give a compile-time check against accidental misuse
(writing through a read-only handle does not type-check); they are not a
security boundary, since a cast defeats them (§4.3 and §13).

### 4.2 A program's generated module: concrete targets from the program manifest

`arg:<name>` (§5.3, G0) lets a **library** say "the scope is supplied by the
consumer". It must never let the **program** supply an arbitrary scope: the
program's own `required_capabilities.json` is the bound. Rules:

1. For every `arg:` the program binds, its own manifest carries a **concrete**
   target (path or glob) for the same `category:action`. A small reviewed file,
   `capability_bindings.json` (D21-reviewed, schema'd in slice 0), pairs each
   library `arg` with the program manifest entries that bound it:
   `{ "library": "typescript/forme-deploy-runner-fs-adapter", "arg": "publicationRoot", "grants": [ {category, action, target}, ... ] }`.
2. The generator **fails** if any paired program entry is missing, or if the
   library's required actions on that arg are not a subset of the paired entries
   (a missing binding is a generation error, never a warning). The program may
   hold *more* than the library needs (a program that also writes elsewhere);
   the bind therefore **delegates the intersection**: for each library arg,
   `issueFsRoot` mints the program-level root and the generated bind immediately
   calls `restrict()` to **exactly the library-declared actions** before the
   handle leaves the bind. The library never receives the program's wider
   actions (write, delete) it did not declare.
3. The generated bind **embeds** those targets. It never accepts a free string
   that becomes authority. Where the concrete target is exact, no path is
   accepted at all. Where it is a glob (`./sites/*`), `main` may pass a
   selector string that is resolved against the *program package root derived
   from the generated file's own URL* and must canonicalise to a path matching
   the embedded glob, or `bindCapabilities` throws `BindingOutOfScope`.
   **Glob semantics are defined, not left to a library:** `*` matches exactly
   one path component (never `/`, never empty, never `.`/`..`); `**` matches
   zero or more components and must be written explicitly; no other
   metacharacters. The selected directory is `lstat`ed and **must be a real
   directory, not a symlink**; its identity (`dev`,`ino`) is captured in the
   same step it is opened (open, then fstat-equivalent compare) so the identity
   recorded is the identity used. Hostile selectors (`..`, `.`, empty, absolute,
   a symlink inside `sites/`, a selector naming a file) are mandatory binding
   negative controls (§8.6).
4. `arg:` is valid for `fs` (and later `ui`) **only** in v1. `proc`, `net` and
   `env` targets are never parameterised: the library's own manifest names the
   program, host:port or variable (§5.7), so arbitrary-program or
   arbitrary-host binding is not expressible.

```ts
// src/boundary/bind.generated.ts  (PROGRAM only; the gate rejects it in libraries)
import { issueFsRoot, programRootFrom } from "@coding-adventures/capability-host-node";
const PROGRAM_ROOT = programRootFrom(import.meta.url);         // not caller-controlled
// Embedded from the PROGRAM manifest: the program may hold more than the library needs.
const PROGRAM_GRANT = { target: "./sites/*", actions: ["read", "list", "write", "delete"] } as const;
// Embedded from the LIBRARY manifest: exactly what is delegated. Never PROGRAM_GRANT's actions.
const LIBRARY_NEEDS = ["read", "list"] as const;
const ADAPTER_MODE = "cooperative" as const;          // explicit; there is no default (§4.4)

export async function bindCapabilities(sel: { site: string }) {   // a selector, validated, never a raw root
  const root = await issueFsRoot(PROGRAM_ROOT, PROGRAM_GRANT, sel.site, { mode: ADAPTER_MODE });
  assertHostOrigin(root);                                          // throws in production if origin !== "host"
  return { publicationRoot: root.restrict(LIBRARY_NEEDS) } as const;   // intersection, set before delegation
}
```

`issueFsRoot` is the only function that turns a path into authority; it takes
the embedded scope, canonicalises, checks containment and the glob, captures
the root's identity (§4.4), and registers the grant (§4.3). Two independent
checks compare declared and minted scope: the **analyzer** rejects any call to
`capability-host-*` issue functions outside a generated bind file, and the
generated suite's *binding conformance cell* asserts, **per library arg, that the
delegated record's action set equals the library's declared set** (library need
== handle grant) and that the record is a subset of the program manifest scope
and reports the adapter mode (§8.4). `assertHostOrigin` is a runtime check that
runs in production, not only in tests.

### 4.3 Sealing: what TypeScript can and cannot do

VER00 §8.6.4 is explicit that structural typing and a constructible witness
token do not establish authority. In TypeScript:

* `Handle<...>` carries a `unique symbol` brand at the type level. That
  prevents accidents, not attacks (a cast defeats it).
* **One registry owns both sides.** `@coding-adventures/capability-registry`
  holds a module-private `WeakMap<object, GrantRecord>` and exports exactly one
  library-visible function, `verify(handle, kind): GrantRecord` (throws on a
  forged or wrong-kind object). The mint side is exported only from the subpath
  `capability-registry/host` and requires an **issuer** object, created once
  per host package with `defineHost(name, origin)` (`origin` is `"host"` or
  `"sim"`). A handle records its origin, so the program's conformance cell can
  assert nothing in a production process has origin `"sim"`.
  `capability-ports` therefore does **not** import the registry (and has no
  `verify`): the first draft's split of `verify` and the seal across two
  packages is removed.
* **Handles are frozen, null-prototype objects**, built by the issuer and
  registered before being returned. Callers trust only the record returned
  by `verify`, never fields on the handle object.
* **Duplicate or dual loads fail closed.** If two copies of the registry load
  (duplicate installs, mixed ESM/CJS), each would have its own `WeakMap`, so
  handles minted by one fail `verify` in the other (fail-open would be worse).
  To make this *detectable* instead of a confusing failure, each copy, at load,
  looks for a version-stamped, frozen sentinel at
  `Symbol.for("coding-adventures.capability-registry.v1")`; if one exists it
  **throws at import time** (`DuplicateRegistryInstance`). The sentinel carries
  no authority and no handles; forging it can cause a denial of service at
  load, never a forged handle. This is the only global the design touches, and
  it holds no mutable service state. The kit's tests run in a single registry
  instance by construction; a negative control loads two copies and requires the
  throw.
* **`defineHost` is unique per name.** It throws on a duplicate name, so a
  second issuer cannot shadow the first. The program's bind asserts
  `origin === "host"` at runtime in production builds. The `/host` subpath is
  better as its own package (`capability-registry-host`) so that libraries never
  have it in their dependency closure at all; the registry's `exports` map
  exposes only the documented entries and blocks undeclared deep imports.
* **Sentinel scope.** The duplicate-load sentinel is per realm (per `vm`
  context/worker). Supported reload patterns (test watch-mode module reloads)
  are documented and handled by resetting the realm, not by weakening the
  throw.
* **Who may import the mint side.** `capability-registry/host` is importable
  only from `capability-host-*` and `capability-sim`. This is enforced by a
  **dependency-closure check from slice 1a** (generator `--check` and the build
  tool fail a library whose closure contains a host/sim/registry-host import),
  not deferred to the later gate slice. The analyzer rule of §10 is the second
  layer.
* **The sim does not use the real mint.** `capability-sim` calls
  `defineHost("sim", "sim")` from the registry's host subpath. It never imports
  `capability-host-node`, so loading the sim does not give a test a way to mint
  real authority.
* Frozen intrinsics (SES-style `lockdown()`) are **not** assumed; patching a
  prototype before a handle is passed could intercept it. Stated gap (§13).

### 4.4 Attenuation, and what the real Node adapter can honestly claim

An `FsDir` handle exposes `dir.sub(name)` (a child directory handle; `name` is a
validated single component) and `dir.restrict({ read: true })` (drop actions).
Both return new frozen, registered handles whose grant record is the
intersection; a handle can never widen. No operation takes an absolute path or
a `..` component. In the **sim** a handle is a directory node, so
`cache/thumbnails` cannot match `cache/thumbnails_x` and attenuation is exact.
In the **Node adapter** a handle is a pinned canonical directory plus identity,
and the claim is weaker, as follows.

**Threat model (explicit).** `capability-host-node` defends against *buggy*
callers and against *non-concurrent* adversarial inputs (hostile names,
pre-existing symlinks, planted `..`). It does **not** defend against a
*concurrently mutating adversary* inside the granted tree on POSIX or Windows,
because Node has no `openat`, `O_PATH`, `RESOLVE_BENEATH` or handle-relative
open: `O_NOFOLLOW` applies to the final component only and intermediate
directories can be swapped between check and use. Therefore:

| Property | Node adapter behaviour |
|---|---|
| Concurrent-mutation adversary | **Out of scope** for the adapter. Operations that cannot be made safe without a native primitive (hardening mode `"hostile"`) **fail closed with `Unsupported`** until a backend exists that has `openat2`/`/proc/self/fd`/`O_PATH` or a native addon, or the process runs under VER22 confinement. The default mode is `"cooperative"` and says so in the grant record. |
| Intermediate components | Every operation walks the path one component at a time, `lstat`s each, rejects symlinks unless the grant allows them, and re-compares the directory identity (`dev`, `ino`) of every ancestor it relied on **before and after** the operation; a mismatch is `Io` (`RootChanged` detail). This narrows the window; it does not close it. |
| Root replaced after mint | The root's identity is captured at mint and re-verified before every operation; mismatch fails with `Io`. |
| `readlink` | Returns a `RelPath` only if the target normalises to a path inside the handle; otherwise it returns `{ outside: true }` without the string, so host paths do not leak. |
| `realpath` and error oracles | `realpath` and every lookup that would resolve outside the handle, or traverse a directory the handle cannot access, report `NotFound`. `PermissionDenied` is reported only for entries *inside* the handle. Existence outside the root is not distinguishable. |
| Recursive remove | Never follows symlinks: each entry is `lstat`ed; a symlink is unlinked itself, never descended; a mount point or device change under the tree stops the walk (`CrossDevice`). |
| Windows | Reparse points, junctions, alternate data streams, device names and 8.3 names: rejected by `relPath` (§5.1) and by a per-component `lstat` check; remaining cases are listed in §13. |

**The adapter mode is explicit.** `issueFsRoot` requires `mode:
"cooperative" | "hostile"` from the generated bind (no default); the binding
conformance cell reports the mode actually in force. **Host paths are scrubbed
at the adapter boundary:** `FsError.message` and `detail` never contain native
paths, only the `RelPath` within the handle and a native error code.

**The Node adapter is therefore not a sandbox.** Confinement evidence comes
from the sim's fault plans (they inject exactly these races, §6), from VER22 /
VER08b for the real process, and from the contract suite that both backends must
pass. This spec does not claim OS confinement.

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
  | "Io" | "Unsupported" | "Aborted";   // "Io" detail "RootChanged" = the handle's root identity changed
export class FsError extends Error { readonly kind: FsErrorKind; readonly detail?: string /* native code, advisory */ }

/** A validated relative path. The brand is a TYPE hint only: `"../x" as RelPath` compiles.
 *  Every backend (sim, host-node, any third party) re-runs `validateRelPath` on entry and never
 *  trusts the brand (§5.1.1). */
export type RelPath = string & { readonly __relpath: unique symbol };
export function relPath(s: string): RelPath;         // throws FsError("InvalidName")
export function validateRelPath(s: string): void;    // same code, exported for adapters to call
export type Component = string & { readonly __component: unique symbol }; // single validated component
export function component(s: string): Component;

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
  readlink(p: RelPath): Promise<RelPath | { readonly outside: true }>; // never returns host paths (§4.4)
}
export interface FsListOps  { list(p: RelPath): Promise<ReadonlyArray<{ name: string; kind: FsStat["kind"] }>>; }  // fs:list
export interface FsCreateOps {                       // fs:create (new things only; never overwrites)
  mkdir(p: RelPath): Promise<void>;                  // exclusive
  createFile(p: RelPath): Promise<FsWriteFile>;      // O_EXCL semantics
  mkdtemp(prefix: Component): Promise<RelPath>;   // prefix is one validated component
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

#### 5.1.1 `RelPath` validation, and why every adapter re-validates

`relPath`/`validateRelPath`/`component` reject the **union** of POSIX, Windows
and macOS hazards, on every host, so a name valid on one CI host is not a trap
on another:

* absolute paths, drive letters (`C:`), UNC (`\\x\y`), `\\?\`, a leading `/` or `\`;
* any backslash and any `:` (alternate data streams, macOS `:`/`/` aliasing);
* NUL and all C0/C1 control characters; `.`/`..`/empty components;
* trailing dot or space in any component; Windows reserved device names
  (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`) **with or without**
  an extension, case-insensitively;
* names not in Unicode NFC, and bidi/format characters (`Cf`: RLO, ZWJ, ZWSP,
  BOM); full confusable detection (UTS #39) is *not* claimed;
* a component over 255 UTF-8 bytes; a path over 4,096 bytes.

Because the brand is castable, **every backend re-validates on entry** with the
same exported code; `link`, `rename` and `sub` additionally enforce their own
constraints (same handle, single component) independently of the caller's type.
The `mkdtemp` prefix is a validated single `Component`. Cast-forged
`RelPath` values are a **mandatory negative control** (§8.6).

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
| G0 | **Parameter-scoped targets (`fs`/`ui` only).** The pilot's manifest targets are prose ("the explicitly selected publication root"), not globs. VER00 §8.6.4 says a library's manifest declares what it *accepts*, but the schema has no way to say "the scope is supplied by the binding". | `forme-deploy-runner-fs-adapter` | Propose reserved target form `arg:<name>` (e.g. `arg:publicationRoot`), valid for **`fs` (and later `ui`) only**; never `proc`, `net` or `env`, where a free target would mean arbitrary program, host or variable. It grants nothing by itself: the program's manifest must carry a concrete target for every `arg:` it binds, paired through `capability_bindings.json` (§4.2); a missing or wider binding is a hard generation error. Needs a schema pattern change, the bindings schema, and analyzer/runtime-conformance handling. Slice 0. |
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
| G11 | Layout reads, canvas, `requestAnimationFrame` | visualizers | Layout reads are `DomPort`'s `geometry` sub-port (BR04 §5.1; the fake returns what the test sets, real layout stays E6); this replaces the deferred `UiMeasure` port. Canvas has no port yet (a gap in BR04 too). rAF is `time:sleep`-like (`FrameClock`). Canvas and rAF deferred. |
| G12 | `net` HTTP vs raw sockets | 11 fetch users | `net:connect` target is `host:port`; `fetch` is a use of it. The port is HTTP-shaped (§5.7); URL-path scoping is not in the taxonomy. |
| G13 | `env:write` as a per-instance overlay; `proc` program profiles (`proc-profiles/<program>.json`) | §5.5, §5.7 | Not in the taxonomy as such. Propose profiles as a reviewed artifact next to the manifest and an overlay-valued env; no global `process.env` writes. |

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
export interface EnvReadOps { get(name: string): string | undefined; snapshot(): ReadonlyMap<string, string> } // env:read; scoped to declared names
```

There is **no `EnvWriteOps` in v1**: `process.env` is a process-global mutable
bag, and a "write" handle would mutate every other component's view. No
surveyed consumer needs `env:write` as such; what they need is to hand a child
process a modified environment. That is an explicit **overlay value** passed to
`proc.run({ env })` (§5.7); it never touches `process.env`. If a future consumer
needs `env:write`, it is added with a per-instance overlay semantics, not a
global one (open item for D21 review, G13). Attenuation is by variable-name
set; reading an undeclared name returns `undefined` and logs a denied attempt in
the sim.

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
export interface ProcExecOps {            // proc:exec; the handle is pinned to ONE program AND its argument profile
  run(args: ReadonlyArray<string>, o?: {
        stdin?: Uint8Array; timeoutMs?: number; signal?: AbortSignal;
        cwd?: FsDir;                 // a validated fs handle, never a string
        env?: ReadonlyMap<string, string>; // explicit overlay; default is EMPTY (not process.env)
      }): Promise<{ code: number | null; signal: string | null; stdout: Uint8Array; stderr: Uint8Array }>;
}
export interface ProcSignalOps { kill(sig: "TERM" | "KILL"): Promise<void> }  // proc:signal, only for children this handle started

export interface NetConnectOps {          // net:connect; the handle is pinned to one host:port
  http(req: { method: "GET"|"HEAD"|"POST"|"PUT"|"DELETE"|"PATCH"; path: string; headers?: Readonly<Record<string,string>>; body?: Uint8Array },
       o?: { timeoutMs?: number; signal?: AbortSignal }): Promise<{ status: number; headers: Readonly<Record<string,string>>; body: AsyncIterable<Uint8Array> }>;
  connect(): Promise<NetStream>;          // raw duplex bytes when HTTP is not the shape
}
export interface NetStream { read(max: number): Promise<Uint8Array | null>; write(d: Uint8Array): Promise<number>; close(): Promise<void> }
```

**Why "pinned program" alone is not attenuation.** A handle pinned to `node`,
`sh`, `bash`, `python`, `ruby`, `perl`, `env`, `xargs`, `find`, `ssh`, or to
`git`/`tar` with unconstrained flags (`git -c core.sshCommand=...`,
`tar --to-command`, `find -exec`) is arbitrary code execution. Therefore:

* **Argument profile.** The generated handle is built from a reviewed
  **program profile** (`proc-profiles/<program>.json`, D21-reviewed): permitted
  subcommands, permitted flags with value kinds, positional kinds, and a
  mandatory `--` before free positionals. The adapter validates `args` against
  the profile and refuses everything else with `PermissionDenied`.
  **Interpreters and shells have no profile and cannot be granted** in the TS
  lane. A package that needs one stays outside the lane (with a documented
  exception), it is not given a nominal handle. Recorded exception:
  `human-language-data`'s five fixed Python readers
  ([HLD01 §4.1](HLD01-human-language-data-host-ports.md#41-processspawner)),
  until #23053 closes.
* **Program resolution happens once, at bind time.** The profile names the
  program; the bind resolves it to a canonical absolute path from the
  profile's pinned location, records its identity (`dev`,`ino`, optionally a
  content hash), and re-checks identity before each run. The adapter **never
  searches `PATH` or the working directory at call time**.
* **Child environment, stdio, fds, cwd.** The child's environment is empty
  unless an explicit overlay is passed; inherited fds beyond 0, 1, 2 are
  closed; stdin is the supplied bytes or closed; `cwd` is an `FsDir` handle
  resolved by the adapter (never a caller string). No shell is used; `args` is
  an array.
* **`proc:exec` is outside the confinement claim.** A child process holds the
  host's ambient authority (all files the OS user can reach), which none of the
  fs handles bound. The handle limits *which program with which arguments*, and
  that is all. The generated escape verdict cannot observe a child's actions
  (the sim's `SimProc` programs are scripted, not real). VER22 observation is
  the only evidence layer for a real child (§13).
* **`net` is pinned to one origin, strictly.** The adapter: rejects any
  caller-supplied `Host`, `Connection`, `Content-Length`, `Transfer-Encoding`,
  `Upgrade`, `Proxy-*` and other hop-by-hop header; rejects CR, LF and NUL in
  the method, path and any header name or value; requires `path` to start with
  `/` and contain no scheme or authority; **does not follow redirects** (a 3xx
  is returned to the caller; a cross-origin follow is a new, separate grant);
  resolves the pinned name **once**, checks the resolved address against the
  declared pin (and refuses private, loopback and link-local ranges unless the
  declared target is exactly that address), and connects to that address, so a
  later DNS answer cannot rebind it (a pinned literal IP is compared directly).
  TLS verification is always on. Response size, header count and header size are
  capped by the handle (declared limits, fail with `Io`), so a hostile server
  cannot exhaust memory.

A `ThreadOps` pair (`spawn(role)`, `post(role, msg)`) is defined in slice 5 with
no TS consumer today.

### 5.8 Per-category summary

| Category:action | Port group | Attenuation | Sim backend |
|---|---|---|---|
| `fs:read/list/create/write/delete` | §5.1 | sub-directory, action subset, read-only file | `SimFs` |
| `time:read` / `time:sleep` | §5.2 | none (not scopable) | `SimClock` |
| `rand:read` | §5.4 | none | `SimEntropy` (seeded) |
| `env:read` (no `env:write` in v1) | §5.5 | name set | `SimEnv` |
| `stdin:read`, `stdout:write` | §5.6 | none | `SimStdio` |
| `proc:exec/signal` | §5.7 | one pinned program | `SimProc` (scripted programs) |
| `net:connect/listen/dns` | §5.7 | one `host:port` | `SimNet` (loopback graph) |
| `thread:spawn/message` | slice 5 | role | `SimWorkers` (deterministic scheduler) |
| `ui:read/write/event` | §5.9 (BR04 `DomPort`) | sub-ports; subtree root not yet (§5.9) | `dom-port` recording and hostile fakes |

### 5.9 `ui` (the DOM), without the DOM

> **Superseded by BR04 (2026-12-25, owner decision "BR04 DomPort").** This
> section used to define its own `UiViewReadOps`, `UiViewWriteOps`,
> `UiViewEventOps` and `UiNode`, to be simulated by a `SimUi`. BR04 has since
> specified, and `typescript/dom-port` implements, a port measured from what
> the generated runtimes call. Two DOM contracts would mean two sets of fakes
> and a choice for every migrating package, so the older design is removed.

The owner's direction, to wrap DOM elements so they can be simulated, stands.
The split between the two specs is:

| Question | Answer |
|---|---|
| What does `required_capabilities.json` declare? | The `ui` category with `read`, `write`, `event` ([D21](D21-capability-cage.md), already in the schema). Unchanged. |
| What is the TypeScript interface? | [BR04 §5](BR04-repo-owned-dom.md#5-layer-1--the-domport-contract) `DomPort`, in [`typescript/dom-port`](../packages/typescript/dom-port/README.md): seven sub-ports (`tree`, `attributes`, `forms`, `focus`, `events`, `geometry`, `components`). |
| What do tests pass in? | `createRecordingDom` and `createHostileDom` from the same package. |
| What runs in a real page? | A thin browser adapter at the application boundary (BR04 B6, #22466; not built). |

Three things this lane asks of every port that BR04 does **not** give `ui`
today. They are recorded here as gaps; nothing below designs them.

1. **Action split.** No mapping from `ui:read`, `ui:write` and `ui:event` to
   `DomPort` methods is defined. The narrowing that exists is by sub-port: a
   consumer is handed only the sub-ports it uses (BR04 §5.1).
2. **Subtree scope.** The `ui` target names a subtree (`#editor`), but a
   `DomPort` offers `documentRoot()` and `parent()`, so it is not scoped to
   one. A manifest target is therefore not enforced at run time.
3. **Seal.** `DomPort` checks its own node handles. The port itself is not a
   `capability-registry` grant (§4.3), so `verify` does not apply to it.

The other rules of §5 meet it like this: no `Element` crosses the port; its
calls are synchronous, as the DOM is, with no `AbortSignal`; and its failures
are typed `Dom*Error` exceptions rather than error values.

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
  | { cap: "proc"; op: string; program?: string }   // `ui` faults are BR04 §6, not this matcher
  | { cap: "env" | "rand" | "stdio"; op: string };
```

Everything is JSON-serialisable and replayable. **A plan is data, never code.**
`BytesRef` is either `{ "b64": "<inline base64>" }` with a hard size cap, or
`{ "sha256": "<hex>" }` resolved **only** inside the package's own
`tests/capability-corpus/blobs/` directory by hash; never a host path or URL.
Plans come from corpus files and fuzz-decoded bytes, so loading one must not
execute anything: a plan is parsed by a strict loader against
`code/specs/schemas/fault_plan.v1.schema.json` (unknown keys, functions, string
"expressions", oversize arrays and unbounded `nth`/`times` are rejected; no
`eval`, no `Function`, no dynamic `import`, no `__proto__` keys), and the sim
interprets only the closed enums in this section. A fuzzed plan that fails
validation is a rejected input (counted as `plan-invalid`, not a finding). A failing run records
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
| fs | `interpose(after: op, mutation)` | **Concurrent modification between check and use.** `mutation` is a **closed data enum** interpreted by the sim, never code: `{kind:"replaceWithSymlink", path, to}`, `{kind:"unlink", path}`, `{kind:"grow", path, bytes}`, `{kind:"shrink", path, bytes}`, `{kind:"swapDir", a, b}`, `{kind:"replaceWithFile", path, content: BytesRef}`, `{kind:"chmod", path, mode}`. It runs after the matched operation completes and before the caller's next one |
| fs | `corruptRead(bits)` | Bit-rot on read |
| fs | `latency(ms)` | Virtual time advances; combined with deadlines it surfaces hangs |
| time | `jump(deltaMs)` backward or forward; `stall`; `skewMonotonic` (a buggy monotonic clock) | Expiry and ordering bugs |
| rand | `constantStream(byte)`, `exhaust` | Tests for "random" values assumed unique |
| env | `missing`, `empty`, `huge`, `malformedUtf8` (lone surrogates) | |
| stdio | `epipe`, `shortWrite(n)`, `eofImmediate`, `partialLine` | |
| proc | `kill(sig)`, `exit(code)`, `timeout`, `stderrFlood(bytes)`, `notFound` | |
| net | `reset`, `partialResponse(bytes)`, `latency(ms)`, `dnsFail`, `refused`, `slowBody(bytesPerMs)`, `status(code)` | |
| ui | See [BR04 §6](BR04-repo-owned-dom.md#6-fault-plans-for-the-hostile-fake); the hostile fake in `dom-port` takes its own `FaultPlan` (superseded 2026-12-25) | That plan's `rewriteText` is a function, so it is not the JSON data this section requires; recorded, not resolved |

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
| `capability-ports` | Types of §5 plus pure helpers (`statOrNull`, `randomUUID` over `fill`, `relPath`/`validateRelPath`/`component`) | Yes (types and pure code; zero host access; does not import the registry) |
| `capability-registry` | The seal `WeakMap`, grant records, `verify` (library-visible), and `/host` subpath: `defineHost`, issuer-only mint and attenuation | `verify` yes; `/host` subpath only from `capability-host-*` and `capability-sim`; **closure-checked from slice 1a** |
| `capability-host-node` | Real adapters over `node:*` | Programs' `src/boundary/` only |
| `capability-sim` | In-memory implementations of every port except `ui` (see `dom-port`), `SimScheduler`, fault-plan engine | **Never** (test-only) |
| `capability-testkit` | Generated-suite runtime: matrix runner, verdicts, hostile generators, negative-control library, fuzz/pbt adapters | **Never** (test-only) |
| `capability-ts-generator` (+ program `required-capabilities-ts`) | §3 | Build tool only |

`ui` has no package in this table: contract and fakes are
`@coding-adventures/dom-port` (BR04 §5.4), and the real adapter is BR04 B6.
That package ships contract and fakes together, so §7.5's `testOnly` rule
cannot be applied to it as written. This is an open point, not a solved one:
the fakes grant no host authority and nothing selects them at run time, but no
gate yet stops production code from constructing one.

For incrementality, slice 1 creates only what it needs and may start with
`capability-ports`, `capability-registry`, `capability-sim` and the generator in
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

### 7.3 The simulated DOM: `dom-port`'s fakes first, dom-core over WebAssembly later

> **Superseded by BR04 (2026-12-25, owner decision "BR04 DomPort").** This
> section recommended writing a TypeScript `SimUi` with its own
> `ui-conformance-v1.json` vectors. The interim TypeScript DOM now exists as
> `dom-port`'s recording fake, so there is no `SimUi` to write.

The reasoning that chose TypeScript first still holds and BR04 takes the same
order: a TypeScript model now, the Rust `dom-core` exposed through WebAssembly
as a second `DomPort` later (BR04 C6, #22473). The divergence risk between the
two is controlled by BR04's differential test: the TypeScript fake and the Rust
DOM run one scenario corpus and must produce the same trees and dispatches
(BR04 §7), which replaces the separate vector set. Neither replaces the UI tier
(E6): layout, real input and rendering still need a real browser (VER00 §6.5).
Everything said about `ui` here is "logic against a simulated view", not "this
works in a browser".

### 7.4 React and web components

`ui-components` (and similar) renders through `react-dom`, which owns the DOM.
Their DOM access is the framework's, not the package's own `document.*` calls,
so the `ui` port does not apply to JSX (nor does `DomPort`).

**Superseded 2026-12-25 for React tests, including Q5:** the owner keeps React
and its interaction tests, which move to the repo-owned DOM of
[BR05](BR05-react-testing-dom.md), not to `react-dom/server` or E6. Of the plan
below, only (a) still applies as practice.

Original plan: (a) hooks and logic move out into
pure functions or reducers tested directly (already the common shape);
(b) rendering is tested with React's server renderer (`react-dom/server`) or
`react-test-renderer`-style output where assertions are structural; (c) the
remaining interaction tests move to the UI tier (E6) rather than keeping
`jsdom`. Where a package really needs a DOM under React, it stays an explicit,
listed exception on the ratchet until that decision (Q5) is made. This is
the least settled part of the plan and is stated as such.

### 7.5 Making sure the simulated host cannot ship

Defense in depth (none individually sufficient). The first three **land with
the sim in slice 1b**, not in the later gate slice:

1. **Package metadata.** `capability-sim` and `capability-testkit` carry
   `"codingAdventures": { "testOnly": true }` in `package.json`. The
   dependency-policy script and build tool treat a `testOnly` package under
   `dependencies` or `peerDependencies` (rather than `devDependencies`) as an
   error.
2. **Import-closure enforcement.** The build tool and the generator `--check`
   fail any file outside `tests/` that imports a `testOnly` package, and any
   file outside `src/boundary/` that imports `capability-host-*` or the
   registry's `/host` subpath; and they walk the dependency closure so that a
   library depending on a package whose `src/` imports the sim fails.
3. **The sim does not depend on the real mint** (§4.3): it has its own issuer
   with origin `"sim"`, and a program's binding conformance cell asserts no
   production handle has that origin.
4. **Built-artifact reachability, on both outputs.** The VER08 reachability
   check runs on (a) published tarballs **and** (b) the *final built program
   bundles* (the output of the program's bundler), where the unit that ships is
   not a tarball. The canary string `CAPABILITY_SIM_CANARY_7f3a` is only a
   **defense-in-depth tripwire**: a minifier can strip or rename it, so the
   reachability check also inspects the bundle's module graph/source map for
   the sim and testkit package ids. Negative controls: a deliberately leaking
   fixture package and a minified bundle containing the sim must both fail.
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
| `FAIL: escape` | **In the sim**, the op log shows access outside the declared scope or an undeclared operation (e.g. a sibling of the granted root, a `write` through a read handle). It does not observe real host effects and cannot see direct host-API calls that bypass the ports; see §13 | `cap-escape` |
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
newline, NUL, or equal to `--`. For `ui` (BR04 §6): selectors with unbalanced brackets,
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
  is replaced with a tripwire (a Proxy that throws and logs) so that a library
  that accidentally calls `Date.now()` fails the cell, independently of the
  static analyzer. Because this mutates process globals, **each cell runs in an
  isolated context** (a `node:vm` context or a worker, with its own intrinsics)
  and cells are otherwise serialised; globals are restored in a `finally` and
  the runner asserts they are restored, failing the run if not. The tripwire is
  a **test aid, not a security control**: code that captured the real
  reference at import time, or that escapes the context, is not caught (§13).
* **Binding conformance (programs).** After `bindCapabilities`, per library arg
  the delegated grant record's actions must **equal** the library's declared
  set, and be a subset of the program manifest's concrete targets, with origin
  `"host"` and the adapter mode reported; a wider, narrower or missing grant
  fails (§4.2). The gate also asserts that every exported library entry point
  calls the generated guard.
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
| Caller passes a cast-forged `RelPath` (`"../x" as RelPath`, backslash, `:`, `CON.txt`, non-NFC) | rejected by sim **and** `capability-host-node` on entry (`InvalidName`) |
| Forged handle object (`{ readFile(){} } as Handle`) | `verify` throws; guard fails closed |
| Two loaded copies of the registry | import-time `DuplicateRegistryInstance` |
| Fault plan containing a function, `eval` string or `__proto__` key | loader rejects; nothing executes |
| `bindCapabilities` given a path outside the embedded program target | `BindingOutOfScope` |
| Hostile selectors: `..`, `.`, empty, absolute, a symlink inside `sites/`, a file | `BindingOutOfScope` or not-a-real-directory error |
| Program grants `write`/`delete`; library declared read-only | delegated handle has exactly `read`+`list`; a write through it is denied; guard rejects a handle with extra actions |
| A `proc` handle resolved from a `PATH` entry or relative cwd | rejected at bind (path must be the profile's canonical absolute path) |
| `proc` handle asked to run `sh -c`, `git -c core.sshCommand=...` | `PermissionDenied` (profile) |
| `net` request with `Host:` override, CRLF in a header, or a cross-origin 3xx | rejected / not followed |

A slice is not complete unless every seeded bug for the categories it adds is
caught, and an additional "the matrix passes on the correct reference" control
shows the suite does not simply fail everything. The pilot adds a **mutation
smoke** in its own CI: re-introduce one of the above defects into a copy of the
adapter and require a red run.

---

## 9. What a package gets, end to end (the pilot)

`forme-deploy-runner-fs-adapter` declares `fs:read/list/create/write/delete`
on the publication root and its sibling transaction trees. After migration:

1. The library's manifest targets become `arg:publicationRoot` (and
   `arg:transactionRoot` if the sibling trees need their own handle rather than
   a parent: the adapter today derives them from the root's parent, which the
   descriptor model must replace with an explicit second handle; Q4). The
   **program** that composes it declares concrete fs targets for the same
   actions in its own manifest and a `capability_bindings.json` pairing them
   (§4.2); the generator fails if they do not cover the library's actions.
2. The generator emits `capabilities.generated.ts` (types for those handles),
   `bind.generated.ts` for the entry point and the generated suite.
3. `src/index.ts` stops importing `node:fs/promises` and `node:path`; it uses
   the handles. The adapter's own parent-identity tracking becomes `FileId`
   comparison through `stat`.
4. The existing tests keep running; new generated cells run alongside. The hand
   written scenario file is about 40 lines.
5. The program's `src/boundary/bind.generated.ts` embeds those concrete
   targets and issues the real handle within them; `main` passes only a
   selector, never a raw root path.

---

## 10. The analyzer and the gate

### 10.1 What is rejected in library `src/`

Reuse `ca-capability-analyzer` (it already detects ambient fs/net/process/env/
time/random/ffi and CWE patterns, and has `--strict` manifest cross-check).
Add a **host-escape** rule set, enforced for every non-boundary file. The
policy is an **allowlist with default-deny**, not a list of known-bad names,
because the first draft's blocklist missed whole module families:

| Class | Rule |
|---|---|
| Imports and `require`/`import()` | **Allowed:** relative imports within the package; `@coding-adventures/*` packages that are in the declared dependency closure and not on the banned list below; type-only imports; and a short reviewed allowlist of known-pure built-ins (`node:buffer`, `node:util` types, `node:assert` in tests, `node:path` only for pure string functions via `node:path/posix` or `/win32`, `node:url` without file access, `node:crypto` limited to hashing/HMAC/cipher *named* imports). **Everything else is rejected by default**, including by prefix: any `node:*`/bare built-in not on the allowlist (`fs`, `child_process`, `os`, `net`, `http(s)`, `http2`, `dgram`, `dns`, `tls`, `worker_threads`, `readline`, `cluster`, `vm`, `module` incl. `createRequire`, `process`, `timers(/promises)`, `perf_hooks`, `v8`, `inspector`, `wasi`, `async_hooks`, `diagnostics_channel`, `repl`, `tty`, `stream` consumers of fds, bare `crypto` random members `randomBytes`, `randomUUID`, `randomInt`, `getRandomValues`, `webcrypto`), and `capability-sim`, `capability-testkit`, `capability-registry/host`, `capability-host-*` |
| Globals (default-deny for host-ish identifiers) | `process` (any member except type positions), `Date.now`, `Date()` called without `new`, `new Date()` with no args, `performance`, `Math.random`, `setTimeout`/`setInterval`/`setImmediate`/`queueMicrotask` used as clocks, `fetch`, `XMLHttpRequest`, `WebSocket`, `EventSource`, `WebAssembly`, `Worker`, `SharedWorker`, `BroadcastChannel`, `MessageChannel`, `Atomics.wait`, `indexedDB`, `localStorage`, `sessionStorage`, `caches`, `crypto`/`globalThis.crypto`, `Deno`, `Bun`, `navigator`, `location`, `document`, `window`, `self`, `console`, `process.binding`/`dlopen`, `import.meta` (any use except in the generated bind file) |
| Aliasing | `globalThis[...]`, `Reflect.get(globalThis,...)`, `Function(...)`, `eval`, `new Function`, indirect `(0, eval)`, destructuring of a rejected global into another name, assignment of a rejected global to a variable |
| Unresolved | Dynamic specifiers the analyzer cannot resolve, computed access on `globalThis`/`process`, and any construct it cannot classify, are `UNRESOLVED`, which **fails** (not a clean pass) |

Each bypass class has a **negative-control fixture** in the analyzer's tests (a
tiny file that commits the violation by that route); the analyzer slice is not
done until every fixture is flagged, and the fixtures also run against the
tripwire layer (§8.4) to show independent detection.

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
| **1a** | `capability-ports` (fs + time types, pure helpers, `validateRelPath`), `capability-registry` (`verify`, seal, `/host` issuer; version-stamped duplicate-load check), `capability-ts-generator` v0 (emits **fs types and guard only**, `--check` freshness **plus the dependency-closure check that libraries cannot reach `/host`, host adapters or the sim**), golden tests, negative controls for forged handles, forged `RelPath` and duplicate registry | A reviewed, deterministic generator and ports, no consumer yet | 0 |
| **1b** | `capability-sim`: `SimFs` (posix profile), `SimScheduler`, fault-plan engine (strict schema loader, closed enums) with `error`, `shortWrite`, `noSpaceAfter`, `crashAfter`; self-tests incl. the seeded-bug reference library; **`testOnly` metadata, import-closure enforcement and the sim's own `origin:"sim"` issuer land here** | A test-only in-memory fs and fault plans usable by anyone, by hand | 1a |
| **1c** | **Pilot adoption** in `forme-deploy-runner-fs-adapter`: manifest `arg:` targets, generated types, adapter uses handles, `capability-host-node` (fs only, `cooperative` mode, `hostile` mode `Unsupported`) with `issueFsRoot` and `capability_bindings.json` in the program boundary, ~10 hand-written fault tests, a host-node contract suite shared with the sim; analyzer `--inventory` report-only | First real consumer; replaces the hand-written bridge | 1a, 1b; the fs-port branch merged |
| **2** | `SimClock`, `SimEntropy`, `SimEnv`, `SimStdio` plus their generated types and host-node adapters; second consumer (`forme-emit-fs` or `forme-source-fs`: `randomUUID`, atomic writes) | Closes the "rand, time, env, stdio" categories | 1a |
| **3** | **Generated failure suite** for the pilot: scenario format, matrix runner, verdicts, `interpose` fault, leak/hang/escape checks, independent-instances test, tripwires; negative controls for slice 1–2 bugs | The headline feature; pilot gains generated cells | 1c |
| **4** | **Fuzz and hostile inputs**: hostile corpora (§8.3), byte-driven scenario decoder on `fuzz`, pbt properties with shrinking, regression corpus replay in CI; nightly budget | Finds what hand-listed faults miss | 3 |
| **5** | Remaining categories: `SimNet`, `SimProc`, `SimWorkers`; generated types, hosts, faults, hostile corpora for each; Windows and macOS `SimFs` profiles if not already earlier | Covers `cli`-style and network packages | 2, 3 |
| **6** | **`ui`**: generate/bind the `ui` category to BR04's `DomPort` (including the action and subtree gaps of §5.9); React guidance (§7.4). The port, fakes, adapter and package migrations are BR04 bricks (B1, B6, E5-E8), not this slice | Lets a `ui` manifest entry mean something; package migrations off jsdom do not wait for it | 1a, BR04 B1 |
| **7** | **Gate enforcement**: host-escape allowlist rule set blocking in CI for opted-in packages; ratchet baseline enforced; built-bundle reachability check on final program bundles (the tarball check and `testOnly` closure already exist from 1b) | Prevents regression; turns the inventory into policy | 1c |
| **8…** | **Migration waves**, one PR per package, ordered by cost/benefit: (i) stdout-only packages (return values instead of printing); (ii) read-only fs consumers (`cli-builder` spec loader, grammar loaders); (iii) read/write fs and process packages; (iv) DOM packages follow BR04's waves E5-E8 (#22483-#22486), which do not wait for slice 6. Each wave also removes Vitest where the package is still on it | Per-package, reversible | relevant slice |
| **9** | Moved to BR04 C6 (#22473): `dom-core` over wasm as a second `DomPort`, with a differential test against the TypeScript fake | Tracked in BR04, not here | BR04 |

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
| W5 | Recursive types (VER04s) | DOM trees (behind BR04's `NodeHandle`) for `ui` claims. |
| W6 | `machine` and `refines` (VER04y) | Crash-consistency: "the publish protocol refines atomic-replace" under `crashAfter`. |
| — | Floats (VER04p), bits (VER04w) | Not needed by this lane. |

Each Warrant slice is a separate PR in the Warrant track; this spec only asks
that they be ordered as above if the capability lane is the driver.

---

## 13. What is NOT proven (coverage honesty, CLAUDE.md rule 19)

* **Registry integrity rests on import discipline.** The seal is a
  module-private `WeakMap` and handles are frozen, but any code that can
  `import "capability-registry/host"` can call `defineHost` and mint. The
  closure check (slice 1a), analyzer (slice 7) and review are what prevent
  that; JavaScript cannot. The `Symbol.for` sentinel can be forged to cause a
  denial of service at load, not to forge handles.
* **Binding conformance compares declared to minted scope**, but a program
  that bypasses its generated bind file and calls a host issuer directly is
  caught only by the analyzer rule, not by the type system.
* **`proc:exec` and `net` are weakly attenuated.** Profiles shrink the
  argument surface; a permitted program still runs with ambient OS-user
  authority and is not observed by the sim. Interpreters/shells are refused,
  not confined. DNS pinning does not cover every rebinding or proxy setup.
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
* **The recording DOM is not a browser.** Layout, real focus, IME, real event
  timing and rendering are out of scope (E6). It and dom-core may diverge until
  BR04's differential corpus (C6) exists and covers enough. BR04 and the
  `dom-port` README list what the port does not check.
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

1. **Q1.** Approve `arg:<name>` for `fs` (and later `ui`) only, plus the
   `capability_bindings.json` pairing that ties each bound arg to a concrete
   target in the *program's* manifest (§4.2). Alternative: keep prose targets and
   bind by a sidecar file only (weaker: the manifest stops being the bound).
2. **Q2.** *Decided 2026-12-25:* BR04's `DomPort` is the contract; its
   TypeScript fakes come first and dom-core over wasm later (§7.3). No `SimUi`.
3. **Q3.** Async-only ports in v1 (no synchronous `fs:read`), with sync call
   sites moving to async or to byte-taking APIs? A sync variant is cheap to add
   later for program startup code only.
4. **Q4.** Pilot shape: does `forme-deploy-runner-fs-adapter` take two explicit
   handles (publication root, transaction root) instead of deriving siblings
   from the parent? The adapter's current design assumes parent access, which
   the descriptor model forbids.
5. **Q5.** *Decided 2026-12-25 for React tests:* the owner keeps React, and
   its tests move to BR05's `dom-env` (§7.4). The question as asked:
   React/`ui-components` and other framework-owned DOM: accept
   documented exceptions on the ratchet until slice 6 guidance, or require a
   specific replacement (SSR assertions plus E6)?
6. **Q6.** Which TypeScript Warrant implementation is the base for the W-slices
   (`warrant-compiler` package or `test-bootstrap/src/warrant.ts`)?
7. **Q7.** `fs:rename`, `fs:watch` and symlink creation as new D21 actions
   (G1, G3, G5), or keep them folded and unsupported?
8. **Q8.** Approve default-deny (allowlist) analyzer policy for library imports
   and globals (§10.1), and no `env:write` or interpreter/shell `proc` grants in
   the TS lane v1 (§5.5, §5.7).

Open technical questions, resolved in the named slice: fuzz target signature
(slice 4); whether stdout `info()` belongs in the port (G9, slice 2); which
second consumer proves the design (slice 2); how the program boundary gets a
manifest-derived scope for `net`/`proc` (slice 5); whether the Windows `SimFs`
profile needs reparse-point modelling beyond junction listing (slice 5).

---

## 15. Revision log: security-review findings and where each was addressed

| # | Severity | Finding | Change (section) |
|---|---|---|---|
| 1 | HIGH | Seal and `verify` split across packages; global-registry fallback forgeable; dual loads; types-only contradiction; free-string mint; handles not frozen | One `capability-registry` owns `verify` and the seal; mint only via `/host` issuers (`defineHost`), origin-stamped; frozen null-prototype handles; `verify` returns the grant record; version-stamped sentinel makes duplicate loads throw at import (§4.3, §7). Two library files with a precise rule (types-only module plus guard) (§3.2, §4.1). Mint takes the embedded program scope, never a free string (§4.2). Dependency-closure check moved to slice 1a (§4.3, §11) |
| 2 | HIGH | `arg:` removes the manifest as the bound; free runtime path | `arg:` is `fs`/`ui` only; program manifest must carry a concrete target for every bound arg, paired in `capability_bindings.json`; generator hard-fails on missing or wider; bind embeds targets and accepts only a validated selector; analyzer rule plus binding-conformance cell compare declared to minted scope; `proc`/`net`/`env` never parameterised; §4.2 example replaced (§4.2, §5.3 G0, §8.4, §9, Q1) |
| 3 | MED | Node adapter TOCTOU/symlink claims | Explicit threat model: cooperative vs hostile modes, hostile `Unsupported`/fail-closed without `openat`-class primitive; per-component identity re-verification; root identity re-check; recursive remove never follows symlinks; `readlink` returns `RelPath` or `{outside}`; `realpath`/error kinds hide outside existence (§4.4, §5.1) |
| 4 | MED | `RelPath` brand castable, weak validator | Union-of-OS-hazards validator, NFC and `Cf` rules, reserved names, trailing dot/space, `:` and `\`; exported `validateRelPath` re-run by every adapter; `Component` for `mkdtemp` prefix; adapters enforce `link`/`rename`/`sub` independently; cast-forged `RelPath` negative control (§5.1.1, §8.6) |
| 5 | MED | `proc`/`net` attenuation nominal | Reviewed argument profiles, interpreters/shells ungrantable, empty child env, closed fds, `cwd` as a handle, `proc:exec` stated outside the confinement claim; `net` header/CRLF/redirect/DNS-pin rules (§5.7, §13, §8.6) |
| 6 | MED | Fault-plan `mutation` undefined, loaded from untrusted bytes; sim-shipping controls late and strippable; sim depended on real mint | `mutation` is a closed typed enum; plans schema-validated on load, no code (§6, §6.1); `testOnly` and import-closure enforcement land with the sim in slice 1b; bundle reachability on built programs, canary demoted to tripwire; sim has its own issuer, no real mint (§7.5, §4.3, §11) |
| 7 | LOW | Tripwires mutate process globals | Per-cell isolated context, serialised runs, restore in `finally` with assertion, labelled not a security control (§8.4) |
| 8 | LOW | Analyzer blocklist gaps | Default-deny allowlist for imports and globals with the listed missing modules and globals; per-bypass negative-control fixtures (§10.1) |
| 9 | LOW | `EnvWriteOps` mutates `process.env` | Dropped from v1; env is read/snapshot; child env is an explicit overlay on `proc.run`; G13 noted for review (§5.5, §5.7) |
| R2-M1 | MED | Bind embedded the program's actions, so a read-only library could receive write/delete; `verify` semantics unspecified | Bind delegates the intersection via `restrict()` to exactly the library-declared actions; guard requires action-set **equality** (`verifyExact`); conformance cell asserts per-arg library need == handle grant; negative control with a write-granting program and read-only library; §4.2 example fixed (§4.1, §4.2, §8.4, §8.6) |
| R2-L1 | LOW | `proc` program located at call time | Resolved once at bind to the profile's canonical absolute path with identity recorded; no `PATH`/cwd search at call time (§5.7, §8.6) |
| R2-L2 | LOW | Issuer uniqueness, runtime origin check, closure | `defineHost` throws on duplicate name; bind asserts `origin==="host"` at runtime in production; `/host` split into its own package; `exports` map blocks deep imports (§4.3, §4.2) |
| R2-L3 | LOW | Glob semantics, directory selection | `*` = one component, `**` explicit; selected dir `lstat`ed as a real directory with identity captured in the same step; hostile-selector negative controls (§4.2, §8.6) |
| R2-L4 | LOW | `BytesRef` undefined | Inline base64 with size cap, or sha256 resolved only in the package's own corpus blob directory; never a path or URL (§6.1) |
| R2-L5/L6 | LOW | Sentinel scope; adapter mode and path leakage | Sentinel per realm, reload patterns documented, throw not weakened (§4.3); adapter mode explicit with no default and reported by the conformance cell; host paths scrubbed from `FsError` (§4.4) |
| R2-INFO | INFO | `net` limits; guard coverage; naming | Response size/header caps (§5.7); gate asserts entry points call the guard (§8.4); `FsDir` used consistently (§5.7) |
| 10 | INFO | Overclaims | Compile-time wording softened (§4.1); string-prefix claim limited to sim/descriptors, Node adapter qualified (§4.4); `FAIL: escape` limited to sim op log with cross-reference (§8.2, §13) |

### 15.1 2026-12-25: the `ui` design is superseded by BR04

Owner decision (verbatim choice): "BR04 DomPort (Recommended): DomPort is the
contract. I amend D21a's `ui` section and TF00's 'CDP client replaces jsdom'
line to point to BR04, so the specs stop disagreeing."

| Changed | From | To | Why |
|---|---|---|---|
| §5.9 interface | `UiViewReadOps`/`WriteOps`/`EventOps`, `UiNode` | BR04 `DomPort` | One contract; it is measured from the runtimes and implemented |
| §7.2/§7.3 simulation | `SimUi` in `capability-sim`, `ui-conformance-v1.json` | `dom-port` recording and hostile fakes; BR04 differential corpus | No second TypeScript DOM |
| §7 adapter | `capability-host-dom` | BR04 B6 browser adapter | Same role, one owner |
| §6 `ui` faults | own matcher and fault names | BR04 §6 | The hostile fake defines them |
| §11 slices 6, 8, 9 | port, sim, adapter, migrations here | bind `ui` to `DomPort`; the rest are BR04 bricks | Migrations should not wait for the generator |

`ui` itself is unchanged as the capability category.

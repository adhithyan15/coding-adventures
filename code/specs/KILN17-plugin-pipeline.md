# KILN17 — Plugins, hooks and the steps API

**Status:** Draft for review. Proposes amendments to KILN00 §5, §8 and §14
(called out in §12). Nothing here is active until the phase that activates
it (§13) lands.

**Generalizes:** [KILN07](KILN07-changelog-package-pilot.md)'s staged pipeline
("JSON decode → generic per-key replay → a domain adapter → explicit action
graph → content-addressed objects → execution"), whose "plugin loading and
scheduling" KILN07 left as subsequent work.

**Builds on:** [KILN00](KILN00-kiln-build-system.md) (actions, keys, scanners,
tools, ledger), [KILN02](KILN02-key-encoding.md) (key encoding),
[KILN05](KILN05-native-bootstrap.md) (isolation),
[KILN08](KILN08-verified-output-cas.md) and
[CAS02](CAS02-reusable-verified-object-store.md) (verified content-addressed
objects), and [CLOC10](CLOC10-pass-plugin-api.md) (a precedent in this repo
for a documented plugin API).

**Hosts:** [`build-tool-package-inputs.md`](build-tool-package-inputs.md) and
[`build-tool-language-rules.md`](build-tool-language-rules.md). Both describe
plugins that run inside this model (§9).

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

---

## 1. Intent

Kiln's core knows no languages. Everything it knows about building Rust,
Python, LaTeX, or this repository's own languages (Twig, Nib, Mosaic and the
ones that come after them) comes from **plugins**. Plugins tap into
**hooks** at defined points of the build, in the spirit of webpack's
plugin system, and compose **steps** with a small set of primitives:
`serial`, `parallel`, `map`, `pipe` and `choose`.

Four requirements shape the design:

1. **New languages build on the steps API, not on the core.** When this
   repository grows a build tool for Twig, that tool is a *language pack*:
   a set of plugins and steps. It is not a change to Kiln.
2. **Every step is hashed over exactly what it consumes.** Work whose inputs
   have not changed is never repeated. Work whose outputs come out
   byte-identical stops a change from travelling further.
3. **Plugins are written in the plugin author's language.** A Ruby engineer
   writes a Ruby step in Ruby. The core is Go, behind one message contract
   with four bindings: Go, a C ABI exported from Go, a stdin/stdout
   protocol, and WebAssembly (§7).
4. **Every plugin is a documented, versioned, changelogged unit.** Changing
   how Kiln does a kind of work is one reviewed change in one place.

The sharded change log of build-tool-package-inputs.md becomes one plugin
among many: a `source` plugin that turns a package's change shards into its
present declaration.

## 2. Vocabulary

| Term | Meaning |
|---|---|
| **Artifact** | Immutable bytes with a schema tag, addressed by SHA-256 (CAS02). Artifacts are the only thing that flows between steps. |
| **Schema** | A named, versioned data contract, such as `kiln.fileset/1`, with a canonical encoding and golden vectors. |
| **Step** | A typed unit of work: input artifacts and parameters in, output artifacts out. Every step comes from a plugin. KILN00's *action* is one kind of step (an `exec` step, §3). |
| **Invocation** | One step applied to specific inputs. The unit of hashing, caching and scheduling. |
| **Hook** | A named point in Kiln's lifecycle where plugins *tap* in (§4). |
| **Plugin** | A versioned unit that provides steps and/or taps hooks. |
| **Language pack** | A bundle of plugins that teaches Kiln one language or workflow (§6). |
| **Graph fragment** | A plugin's description of work, built from steps and combinators (§5). It is data, never work being done. |
| **Memo** | The record "invocation key K produced artifacts D₁…Dₙ" (§8.3). It extends the ledger's "key K passed". |

## 3. Steps

A step has a **kind**. The kind fixes its contract and its **capability
ceiling**: the most authority any step of that kind can be given. A plugin
declares what each of its steps needs in `required_capabilities.json`. Kiln
grants the declared needs, attenuated to the ceiling, and nothing else.

| Kind | Does | Ceiling | Examples |
|---|---|---|---|
| `derive` | Pure function from artifacts to artifacts | **None.** No filesystem, environment, clock, randomness, network or processes. | rule expansion; compaction of a replayed log; tsconfig `extends` closure; rendering a legacy BUILD front |
| `scan` | Pure function from a manifest to a dependency list | None | `py-path-deps`; `cargo-path-deps` |
| `source` | Turns repository content into artifacts. **Built-in only** (§6.1). | Read access to exactly the matched tracked files, through `Source` | `files`; `changelog-log` |
| `toolchain` | Resolves a declared tool into a verified tool artifact. **Built-in only.** | `Tools.Provide` for its declared names, plus the version probe | `python`; `ghc`; `twig` (built in this repo, KILN00 §11.1) |
| `exec` | Runs a tool in a work root on staged artifacts. The runner is **built-in**; plugins supply argv and declarations. | KILN00 §9: a work root, declared tools, network only in a pinned `fetch` | compile; test; `latexmk`; a legacy BUILD front |
| `observe` | Receives a snapshot of a finished run's events and writes reports | Read-only events; a write-only report sink; must be confined (§10) | timing reports; PR summaries; coverage dashboards |

`derive` and `scan` are the **pure** kinds. `source` and `toolchain` are the
**observing** kinds. `exec` is the **effectful** kind. `observe` is
**outside the build**: it runs after the build, on a redacted snapshot of
events, under confinement. Its failure or timeout is reported and never
fails the run. Its outputs can never be inputs to any step.

## 4. Hooks

### 4.1 Hook types

Webpack's hooks are callbacks that may mutate shared state. Kiln's hooks
must also stay hashable and deterministic, so every tap is a step: it takes
artifacts and returns artifacts. A hook's type decides how its taps
combine.

| Type | Taps run | Result | Webpack analogue |
|---|---|---|---|
| `series` | One after another | Every tap's output, in tap order | `AsyncSeriesHook` |
| `parallel` | Independently | Every tap's output, in tap order (not finish order) | `AsyncParallelHook` |
| `waterfall` | One after another; each receives the previous tap's output | The last tap's output | `SyncWaterfallHook` |
| `one` | Every tap runs | The single non-empty answer. None, or more than one, is an error (`KILN_HOOK_AMBIGUOUS`) unless the package's log names its rule | `SyncBailHook`, made strict |
| `append` | Independently | Fragments the host *adds* to an existing graph; a tap cannot delete or change existing nodes | none; Kiln-specific |
| `event` | After the run, as `observe` steps | Nothing that can enter the build | `done`, `stats` |

**Tap order is declared, never incidental.** Each tap has a `stage` integer
and a plugin name, and order is by `(stage, plugin name)`. Registration
order, load order and finish order never matter. Order only decides
sequence in `series` and `waterfall`. It never decides *who wins*, because
the only hook with a winner, `one`, requires exactly one answer at every
stage.

**Keys.** A hook invocation's key includes the ordered identities of its
taps. A consumer is keyed on the hook's output digest (§8.2). Adding a tap
therefore changes downstream keys exactly where the hook's output bytes
change, and nowhere else.

### 4.2 The hooks

The initial catalogue follows a package from discovery to verdict. New
hooks are added by amending this table, with a changelog shard in the
`kiln-core` unit.

| Hook | Type | Input → output | What taps do |
|---|---|---|---|
| `discover` | `parallel` | tracked file listing → package candidates | Each language pack proposes the directories it recognizes |
| `claim` | `one` | a candidate → owning pack and rule | Exactly one pack may claim a directory (build-tool-language-rules.md §7) |
| `declare` | `waterfall`, **built-ins and owning pack only** | package → `kiln.declaration/1` | `changelog-log` replays the log; the owning pack adds derived inputs |
| `dependencies` | `parallel`, **owning pack only** | declaration → `kiln.deps/1` | The owning pack's manifest scanners |
| `tools` | `parallel`, **owning pack only** | declaration → tool names | The owning pack names tools; built-in `toolchain` steps resolve them |
| `expand` | `waterfall`, **owning pack only** | declaration, deps, tools → graph fragment (§5) | The pack's rule produces the package's steps |
| `extend` | `append` | graph fragment → added fragments | Cross-cutting plugins add steps to the packages they declare |
| `render` | `one` | graph fragment, host → `kiln.front/1` | Legacy BUILD front rendering, on legacy hosts only |
| `run:done` | `event` | redacted event snapshot → reports | Timing, summaries, dashboards |

**Who may tap what.** Kiln enforces the restrictions in the type column.
After `claim`, a package's `declare`, `dependencies`, `tools` and `expand`
taps are invoked only for built-in plugins and the pack that claimed it. A
tap from any other plugin is not invoked for that package, and its
registration on those hooks fails unless it declares itself a language
pack. A cross-cutting plugin acts only through `extend`.

**Cross-cutting plugins.** `extend` is where webpack-style customization
pays off. A plugin can add steps to *every* package without any language
pack knowing about it. Examples:

- the capability analysis this repository requires (CLAUDE.md, items
  17–19) as a test step on every package;
- a coverage gate; or
- a license or secret lint.

Today each of those would be edited into thousands of BUILD files or into
every build tool.

`extend` is deliberately weaker than webpack's hooks:

- **Additive only.** The host merges what a tap returns. A tap never sees a
  writable graph, so it cannot remove a test, weaken a gate or replace a
  step. An added fragment may consume existing nodes' outputs, but it can
  add no input or edge *into* an existing node, because that would change
  the existing node.
- **Scope enforced by the host.** A plugin's `plugin.json` names the
  languages or packages it applies to, and the host invokes its taps only
  for those packages. Anything else the tap returns is refused.
- **Required steps.** A step a policy marks `required` (for example, the
  capability gate) can be removed by no plugin, the owning pack included.
  A fragment that omits one is refused. The policy lives in
  `code/kiln/plugins/required.json`, under CODEOWNERS. Like KILN00's
  `lint.toml`, it is read from the base branch, on trusted runs and on PR
  runs alike, so a PR cannot unmark its own gate.

## 5. The steps API: graph fragments and combinators

A plugin never *runs* work. It *describes* work as a graph fragment, built
from steps and five combinators. The planner sees the whole graph before
anything runs (KILN00 §1), and the scheduler decides real parallelism from
the graph's edges.

| Combinator | Meaning |
|---|---|
| `serial(a, b, …)` | `b` starts after `a`; each may consume earlier outputs by name |
| `parallel(a, b, …)` | No ordering between them; results are collected in written order |
| `map(collection, f)` | One copy of `f` per element, such as per source file; results in collection order |
| `pipe(a, b, …)` | `b` receives exactly `a`'s outputs (a waterfall of steps) |
| `choose(a, b, …)` | Use the first alternative whose preconditions hold; decided at plan time from artifacts, never from timing |

Fragments are artifacts themselves (`kiln.graph-fragment/1`), so the
expansion of a package is hashed and cached like everything else. A step
whose output decides the shape of later work (a scanner, or a `map` over
files a step generates) is resolved by evaluating the plan in stages, as
KILN00 §14 already does for scanners. Only confined pure steps and built-in
`source` steps may decide the graph's shape. Where a shape-deciding
scanner is unconfined (a stdio scanner on macOS or Windows, for example),
the run may still use it but is untrusted (§10). The plan is reported as
incomplete until every such stage has run, and the planner caps fragment
size, `map` width, nesting depth and the number of stages, and refuses
cycles.

A Twig pack, for example, might expand a package to:

```
serial(
  toolchain:twig,
  map(sources("src/**/*.twig"), exec:twig-compile),
  exec:twig-link,
  exec:twig-test
)
```

Each `twig-compile` is its own invocation with its own key. Editing one
`.twig` file recompiles that one file. If the compiled bytes come out
identical, nothing downstream runs. KILN00 §3 already reserves this kind of
file-level work for tools built in this repository; this is how such a tool
gets it without touching the core.

## 6. Plugin units and language packs

### 6.1 Layout

```
code/kiln/plugins/<name>/
  plugin.json                steps, hooks tapped (with stages), schemas, binding
  required_capabilities.json what each step needs, within its kind's ceiling
  README.md                  what it does, its parameters, examples
  CHANGELOG.d/_meta.md       sharded changelog
  vectors/                   golden inputs → outputs, for every step
  <implementation>           see §7
```

A **language pack** is a plugin that depends on other plugins and taps
`discover`, `claim`, `declare`, `dependencies`, `tools` and `expand` for its
language. The repository's packs live in `code/kiln/plugins/` like any other
plugin. Kiln ships with **no** language pack built in. Only the generic
plugins it needs to start are built in: `files`, `changelog-log`,
`rule-expand`, and `toolchain` steps for tools in the tool table.

**Observing and effectful kinds are built-in only.** Packs configure
`source`, `toolchain` and `exec` steps through parameters (patterns, tool
names, argv, declared inputs and outputs), and the built-in implementations
do the reading, resolving and running. The plugin contract has no
callbacks into Kiln, so a non-built-in plugin could only implement those
kinds by reading the host directly. That is refused. Packs implement
`derive`, `scan` and `observe` steps.

Language rules keep their tree, `code/kiln/rules/<name>/`
(build-tool-language-rules.md §3), with the same unit shape. A rule unit is
a `derive` step implemented as a rule file.

Plugin names follow the grammar of build-tool-language-rules.md §3.1, and
plugins are found by name, never by path.

### 6.2 Identity and changelog

A plugin's **identity** is the SHA-256 of a domain-separated frame over:

- `plugin.json`;
- `required_capabilities.json`;
- the **implementation identity**: the full closure that executes, by
  binding (§7.4);
- the identities of the plugins it depends on; and
- its schema versions.

The README, changelog and vectors are not part of it. Kiln computes every
identity itself, from captured bytes, at run time. Nothing is pinned or
bumped by hand, and a plugin's own claim of its identity is only compared
with Kiln's (§7.1).

A change to a plugin's identity MUST add a shard to its `CHANGELOG.d/`
(guard, §11). The shard says what changed, why, and whether outputs change
for existing inputs.

## 7. Native APIs: one contract, four bindings

### 7.1 The contract

Everything that crosses between Kiln and a plugin is a canonical message
under one schema family, `kiln.plugin-io/1`:

- a handshake, in which the plugin states its ABI version and the identity
  it believes it has. Kiln compares that claim with the identity it
  computed (§6.2) and refuses a mismatch (`KILN_PLUGIN_IDENTITY_MISMATCH`);
- a describe request, answered with the plugin's steps and taps;
- an invoke request: a step name, parameters, and input artifacts as
  `(role, schema, bytes)`;
- an invoke response: output artifacts, or a structured error.

There are no paths, file handles, host strings, pointers or callbacks into
Kiln's memory. A plugin's view of the world is the bytes it is given. Every
binding carries exactly these messages, and the golden vectors are shared
across bindings, so a step behaves identically however it is loaded.

### 7.2 The bindings

| Binding | How it loads | Who it is for | Confinement |
|---|---|---|---|
| **Go SDK** (`code/packages/go/kiln-plugin`) | Compiled into Kiln | Built-in plugins | Reviewed core code; pure built-ins take no host interfaces |
| **stdio protocol** | Kiln starts the plugin as a process, from a captured read-only copy of its closure (§7.4), and exchanges length-prefixed `kiln.plugin-io/1` frames over stdin/stdout | **The default for every language**: Ruby, Python, TypeScript, Twig. It needs only stdin and stdout, so even a brand-new language can implement it. | Confined only under the **pure-step sandbox profile** below (Linux today). Elsewhere it is unconfined, and §8.3 and §10 restrict it accordingly |
| **C ABI** (`libkiln`, built from Go with `-buildmode=c-shared`) | A host program loads `libkiln.so`, `.dylib` or `.dll` through its own FFI | Programs that *embed* Kiln: a Ruby or Python tool that builds a graph and runs it, and registers callbacks for its own steps | None. Callbacks run inside the host process with its full authority (§10) |
| **WebAssembly** | Run by this repository's `code/packages/go/wasm-runtime` | Pure steps (`derive`, `scan`) written in any language that compiles to WebAssembly, including Nib and, later, Twig | Full on every host **once phase 4 lands** (below) |

**Why stdio is the default, and not the C ABI.**

- A process boundary contains crashes.
- It can be sandboxed.
- It needs no FFI.
- It avoids a known limit of Go shared libraries: a process can hold only
  one Go runtime, and two Go-built shared libraries in one process do not
  mix.

**The pure-step sandbox profile.** KILN00 §9.6 items 1–4 protect Kiln's own
state, but they do not stop a step reading the host. A stdio `derive` or
`scan` counts as confined only when it also runs with all of these:

- a network namespace with no interfaces;
- a root filesystem holding only its captured closure, read-only, plus a
  minimal `/dev` (`null`, `zero`, `urandom` and nothing else);
- no host `/etc`, `/usr`, `/proc` beyond what the closure lists;
- a fixed locale, timezone and environment set by the SDK; and
- §9.6 items 1–4.

Anything less is unconfined.

**What WebAssembly needs before it confines anything.** Today
`wasm-runtime` has no fuel metering, and it allocates memory without limit
when a module declares no maximum. Phase 4 MUST add:

- a host-imposed memory maximum;
- deterministic fuel metering;
- recovery of any interpreter panic into a host error, which is never
  memoized (§8.3);
- the runtime's identity in every key (§7.4); and
- canonical NaNs, or refusal of float opcodes, proven by vectors on amd64
  and arm64.

The C ABI still matters, because it lets any language *drive* Kiln, not
just extend it. Both carry identical messages, so a plugin can move between
them without changing its steps.

### 7.3 The C ABI

The C surface is deliberately small. All data crosses as canonical message
bytes, so the C API never grows when the model grows:

```c
/* libkiln.h, ABI version 1 */
typedef struct { const uint8_t *ptr; size_t len; } kiln_bytes;
typedef uint64_t kiln_handle;   /* opaque, validated; 0 is invalid */

/* A step callback. `request` is owned by Kiln and valid only during the
   call. On success the callback sets *response to a buffer obtained from
   kiln_alloc and returns 0. On error it returns nonzero, and Kiln frees any
   response it set. */
typedef int (*kiln_step_fn)(void *ctx, kiln_bytes request, kiln_bytes *response);

uint32_t    kiln_abi_version(void);
kiln_handle kiln_open(kiln_bytes config);
int         kiln_register(kiln_handle h, kiln_bytes plugin_json,
                          kiln_step_fn fn, void *ctx);
int         kiln_plan(kiln_handle h, kiln_bytes request, kiln_bytes *plan);
int         kiln_run(kiln_handle h, kiln_bytes plan, kiln_bytes *result);
uint8_t    *kiln_alloc(size_t len);
void        kiln_free(kiln_bytes b);
void        kiln_close(kiln_handle h);
```

The rules a binding author can rely on:

- **Memory.**
  - Every buffer that crosses the boundary is allocated with C's allocator,
    never in Go memory. That is what cgo requires: C must not keep Go
    pointers.
  - Kiln tracks every `kiln_alloc` allocation. A response whose pointer it
    did not allocate, or whose length exceeds that allocation, is refused
    and never freed (`KILN_ABI_BAD_BUFFER`). `kiln_free` refuses a pointer
    it did not allocate, and refuses a second free of the same pointer.
  - Kiln copies what it needs before a call returns, and keeps no pointer
    into caller memory.
- **Threads.** Callbacks run on the thread that called `kiln_plan` or
  `kiln_run`, one at a time. Host languages with an interpreter lock (Ruby,
  Python) therefore never see a callback on a foreign thread.
- **Re-entrancy.** Calling `kiln_plan` or `kiln_run` from inside a callback
  is refused.
- **Handles.** A handle used after `kiln_close` is refused.
- **Panics.** Every exported function recovers Go panics and returns an
  error code. A panic never crosses into C.
- **Fork.** Forking a process after loading `libkiln` is unsupported.
- **Bounds.** Every buffer is bounded and strictly decoded.
- **Trust.** An embedding process is never `Trusted()` (§10). Its
  registered steps live in a separate identity namespace, `embedded:`,
  derived from `plugin_json` and a per-run nonce. That identity can never
  equal a repository plugin's, so an embedder cannot claim to be a reviewed
  plugin.

### 7.4 Implementation identity, by binding

The identity is the closure that actually executes. "Computed at run time"
(§6.2) means Kiln derives it from bytes, never from a declared version.
Kiln captures it once,
into a private read-only directory or into memory, and executes only from
that capture. A plugin's files are never loaded from the checkout, which an
earlier legacy step in the same run could have rewritten
(build-tool-language-rules.md §3.5).

| Binding | Implementation identity |
|---|---|
| Built-in | Digest of the plugin's Go package source, its in-repo dependencies, the `go.sum` module closure and the Go toolchain version. Recorded when Kiln is built, and checked against the running binary when Kiln starts |
| Rule file | The rule unit's identity (build-tool-language-rules.md §3.3) plus `rule-expand`'s identity |
| WebAssembly | Module bytes, plus the identity of `wasm-runtime` and its dependencies, plus the ABI version |
| stdio | The launcher argv, plus the digest of the **captured closure tree that is actually mounted**: interpreter, SDK, plugin source and installed dependencies, byte for byte. The host fingerprint is included too, unless every part of the tree came from verified Managed downloads (fail closed) |
| C ABI | `embedded:` + digest of `plugin_json` + per-run nonce (§7.3) |

The binding and its confinement class (confined or unconfined) enter every
invocation key (§8.1). Vectors show that two bindings agree on the vectors;
they do not prove that they agree everywhere else, so the key keeps them
apart.

### 7.5 Language SDKs

Each language gets a thin SDK that speaks the stdio protocol and, where
useful, wraps the C ABI. Examples are `code/packages/ruby/kiln_plugin` and
`code/packages/python/kiln-plugin`. Each SDK is an ordinary package in this
repository, with tests against the shared golden vectors. A Ruby step looks
like Ruby:

```ruby
require "kiln_plugin"

# A scan step: reads a Gemfile, returns path dependencies.
KilnPlugin.define "ruby-path-deps", kind: :scan do |step|
  step.input  :manifest, schema: "kiln.file/1"
  step.output :deps,     schema: "kiln.deps/1"

  step.run do |inputs|
    gemfile = inputs.manifest.text
    paths = gemfile.scan(/path:\s*["']([^"']+)["']/).flatten
    { deps: KilnPlugin::Deps.from_paths(paths) }
  end
end
```

The SDK handles framing, canonical encoding and the vectors. Its author
never sees Go.

## 8. Hashing, caching and pipelining

### 8.1 Invocation keys

An invocation key is the SHA-256, under a new KILN02 domain tag, of:

1. the core semantics version: the meaning of hooks, combinators and this
   preimage, bumped by hand and fixed by golden vectors;
2. the step kind, the **step name**, its declared output roles and schemas,
   and the providing plugin's identity (§6.2);
3. the binding and its confinement class (§7.4);
4. the canonical parameters. A pure step whose output depends on the
   platform, such as a rule with a platform overlay, MUST take the platform
   as an explicit parameter;
5. each input artifact as `(role, schema, SHA-256)`, in role order;
6. for a hook invocation: the ordered identities of its taps (§4.1);
7. for `source`: each matched file as `(path, kind, mode, SHA-256)`, sorted
   by path, as KILN02 §3.5 does for inputs;
8. for `toolchain`: the platform, the tool table entry and, for a
   host-provided tool, the host fingerprint and the full check output
   (KILN00 §8 items 3 and 9);
9. for `exec`: everything KILN00 §8 lists for an action, except that
   consumed upstream results under qualified isolation are named by
   artifact digest (§8.2).

Confined pure invocations carry no implicit platform. A `derive` or `scan`
result computed on Linux is the same work on Windows and macOS.

### 8.2 Pipelining by output digest

A consumer is keyed on the **digests of the artifacts it reads**, not on the
keys of the steps that produced them.

**Byte-identical outputs stop propagation:**

- Editing a change shard's `note` text: the replay yields the same
  declaration, so nothing downstream runs.
- Reformatting a rule without changing its expansion: the cheap
  `rule-expand` steps run for every package, which is how a rule change is
  still checked everywhere. Their outputs are identical, so no isolated
  test runs.
- Recompiling one `.twig` file to identical bytes: nothing downstream runs.

**Upgrades travel exactly as far as they matter.** A Python bump changes
the `toolchain:python` artifact. Every step that consumes it gets a new
key, and nothing else does.

**This is not KILN00's paused dependency cutoff.** That cutoff skips a
consumer *whose inputs changed*, on the strength of an unchanged interface;
it stays paused. Here the consumer's inputs did not change. The result is
sound only where the consumer's key covers everything it can read:

| Step | Reads | Keyed on upstream by |
|---|---|---|
| `derive`, `scan` in WebAssembly (after phase 4) or as a pure built-in | Confined to its inputs | artifact digest |
| `derive`, `scan` over stdio under the pure-step sandbox profile (§7.2) | Confined to its inputs and its captured runtime closure, mounted read-only; determinism tested, not assumed | artifact digest |
| `derive`, `scan` unconfined (stdio elsewhere, or the C ABI) | Anything | artifact digest; memoized for this run on this host only (§8.3) |
| `source`, `toolchain` (built-in) | Only what their key lists | artifact digest; the toolchain probe runs on every use, memo hit or not |
| `exec` under qualified KILN05 isolation | Its declared inputs | artifact digest (amends KILN00 §8 item 8) |
| `exec` with legacy authority, including rendered legacy fronts | Anything | **unchanged.** KILN03 keys and KILN04 traced manifests, plus the three-part key of build-tool-language-rules.md §6: rendered bytes, rule identity and renderer identity. A toolchain bump that renders identical bytes still misses. |

### 8.3 The memo

A memo record maps an invocation key to its output artifact digests and its
**provenance**: the producer's binding, its confinement class and the run.
The bytes live in the CAS (CAS02, KILN08). Memo records follow the ledger's
rules (KILN00 §10): strict canonical encoding, immutable segments,
tombstones, and shared writes **only from trusted runs**. A hit is used only
when every named artifact is present in the CAS and verifies on read.

- **Shared across runs and hosts:** outputs of confined pure steps and of
  built-in `source` steps. Shared `toolchain` resolutions are reused only on
  a matching host fingerprint, and the probe still runs.
- **This run, this host only:** outputs of unconfined steps.
- **Never across runs:** `exec` products. KILN00 §7.3 stands. An `exec` test
  still gets the ledger's existing pass skip.

**Determinism is tested, not assumed.**

- The first shared write for a new plugin identity requires two executions
  with identical output.
- Trusted runs then re-execute a sample of pure memo hits.
- Conformance runs every plugin's vectors on Linux, macOS and Windows, on
  amd64 and arm64, through every binding the plugin ships.
- SDKs pin interpreter seeds that would otherwise vary output (for example
  `PYTHONHASHSEED=0`).
- A mismatch quarantines that plugin identity: no memo writes, and every
  invocation runs. Quarantine records are protected against rollback in
  the same way as ledger tombstones (KILN00 §10.5).

**Errors.** Only structured errors that a pure step returns itself are
memoized. Limit, timeout, transport, decode and host errors, including a
recovered interpreter panic, are never memoized. A fuel error may be
memoized only because fuel metering is deterministic. An `exec` failure is
never memoized as a pass.

The daily full run that ignores the ledger (KILN00 §10.5) also ignores the
memo.

## 9. How the build-tool specs fit

| Concern | As a plugin | Spec |
|---|---|---|
| Per-package append-only log; replay, tombstones, compaction | `changelog-log` taps `declare` | build-tool-package-inputs.md §4 |
| Declared input patterns | `source:files` | build-tool-package-inputs.md §5 |
| tsconfig, Cargo and Cabal derivations | language packs tap `declare` with `derive` steps | build-tool-package-inputs.md §6 |
| Language rules | `derive` steps as rule files; packs tap `expand` | build-tool-language-rules.md §3 |
| Manifest scanners | `scan` steps on `dependencies` | build-tool-language-rules.md §5.2 |
| Toolchains and the version probe | `toolchain` steps on `tools` | build-tool-language-rules.md §4 |
| Discovery and the one-carrier rule | `discover` and `claim` | build-tool-language-rules.md §7 |
| Rendering legacy BUILD fronts | `render-legacy-front` taps `render` | build-tool-language-rules.md §5.4 |

The security rules in those specs still apply inside their plugins:

- strict admission and tracked-only reads;
- the name grammar and escaping;
- executed bytes are the keyed bytes;
- the plain statement that rendered fronts keep legacy authority;
- the three-part key for legacy fronts (§8.2).

This document adds the frame they run in. It does not relax any of them.

## 10. Security

- **No unconfined plugin in a trusted run.** KILN00 §9.6 item 5 already says
  "no enforcement, no trust". It applies to plugins exactly as it does to
  actions:
  - A trusted run executes a stdio plugin or an observer only under KILN00
    §9.6 items 1–4. Under those items the plugin cannot reach the ledger,
    the delta, the memo, the CAS staging area or the tool store.
  - A plan that needs an unconfined plugin makes the run untrusted, for
    the ledger and the memo alike.
  - A process that embeds `libkiln` is never `Trusted()`.
  - Keeping an unconfined plugin's *outputs* out of the shared memo is not
    enough on its own; this rule is what protects Kiln's state.
- **Ceilings are enforced by the host, never by a plugin's declaration.**
  - WebAssembly modules may import nothing outside the ABI; any WASI import
    is refused at load (`KILN_PLUGIN_FORBIDDEN_IMPORT`).
  - Pure built-ins take no host interfaces.
  - `source`, `toolchain` and `exec` are built-in only (§6.1).
  - No parameter, artifact or dependency can widen a grant.
- **Identity cannot be borrowed.** Kiln computes identities from captured
  bytes (§6.2, §7.4). A handshake claim that differs is refused. Embedded C
  ABI steps live in their own namespace.
- **The binding confines what it can, and the spec says so.**
  - A stdio plugin outside §9.6 has whatever the operating system gives
    the process. Kiln still starts it with a scrubbed environment, a
    private empty working directory, its captured closure, and only its
    message pipe. That is hygiene, not containment.
  - A C ABI callback runs with its host program's full authority. Nothing
    confines it.
- **Cross-cutting taps cannot weaken a build.** `extend` is additive and
  scope-checked by the host, and `required` steps cannot be dropped (§4.2).
  The PR check lists, per package and per host:
  - every step a plugin added;
  - every test or gate step that was removed or shortened; and
  - the rendered diff for legacy fronts (build-tool-language-rules.md §8).
- **Plugins are executable authority, and plugin changes are visible.** The
  PR check also lists every plugin whose identity changed and every hook
  whose tap list changed. CODEOWNERS covers `code/kiln/plugins/` and
  `code/kiln/rules/`.
- **Observers see redacted events.** Events carry digests, step names,
  timings and verdicts. They never carry environment values, file contents
  or tool output, except where a policy names an output for a report.
- **Memo poisoning.** Only trusted runs write the shared memo. Hits require
  CAS presence and verification on read. Pure outputs are double-run before
  their first shared write and sampled afterwards. This is defense in depth,
  not a proof (§14).
- **Resource bounds.**
  - Pure invocations: fuel, memory and size caps.
  - Stdio plugins: a wall-clock limit, memory and process-count limits, a
    process-group kill, and caps on output and stderr.
  - Planning: caps on fragment nodes, `map` width, nesting depth and stage
    count (§5).
  - Every message is bounded and strictly decoded, whatever the binding.

## 11. Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Plugin changelog | a plugin's identity changes without a new shard | change an implementation with no shard |
| Step name in key | two steps of one plugin share a key | two `scan` steps that differ only by name, on one input |
| Implementation identity | a change to the executed closure leaves the key unchanged | change only the SDK, the interpreter version, an installed native gem, the Go toolchain or `wasm-runtime` |
| Captured execution | a plugin loads code from the checkout | rewrite a plugin's source in the checkout during the run; the run must be unaffected |
| Identity claim | a handshake claiming another plugin's identity is accepted | a stdio plugin that claims a reviewed plugin's identity |
| Forbidden import | a WebAssembly plugin imports outside the ABI | import `fd_read`; import `clock_time_get` |
| Capability ceiling | a step declares more than its kind allows, or a non-built-in implements `source`, `toolchain` or `exec` | a `derive` step declaring filesystem read; a stdio `toolchain` plugin |
| Tap order | a hook's result depends on load or finish order | load two plugins in both orders; finish two parallel taps in both orders |
| Ambiguous claim | two taps on a `one` hook both answer, at any stages, without `KILN_HOOK_AMBIGUOUS` | two packs claiming one directory at different stages |
| Additive extend | an `extend` tap removes or changes a node, adds an edge into one, or touches a package outside its scope | a tap returning a fragment without the package's test step; a tap answering for an undeclared package; a tap adding an input to an existing test |
| Owning pack | a non-owning, non-built-in plugin's tap runs on `declare`, `dependencies`, `tools` or `expand` | a foreign `declare` tap that drops a test input |
| Pure sandbox | a confined stdio pure step reads the host or the network | a `derive` that reads `/etc/hostname`; one that opens a socket |
| Required steps | a fragment omits a `required` step | an owning pack's rule that drops the capability gate |
| Untrusted when unconfined | a trusted run executes an unconfined plugin, or an embedding process reports trusted | an unsandboxed stdio plugin that writes the memo delta; a `libkiln` host claiming trust |
| Binding parity | a step's vectors differ between its bindings | a fixture step that behaves differently over stdio |
| Determinism | a pure step's double-run, re-run or cross-host vector differs | a fixture that mixes a counter into its output; Python hash order without a pinned seed |
| Host toolchain | a host-provided toolchain resolution is reused on a different fingerprint, or without the probe | reuse a resolution on a different runner image |
| Error memo | a limit, timeout, transport or host error is memoized | time out a pure step on one host; the next host must re-run it |
| Legacy key | a legacy front is skipped after a toolchain bump that renders identical bytes | bump `python` only; every Python legacy test must miss |
| Cutoff soundness | a legacy `exec` step is skipped on identical upstream bytes alone | a legacy step whose only change is an undeclared read |
| Memo verification | a hit is used without CAS presence and verification | corrupt one CAS object; the hit must miss |
| Observe isolation | an observer's output becomes an input, or an observer affects the build | a step declaring an `observe` report as input; an observer that writes a tracked file |
| C ABI buffers | a foreign pointer or overlong length is accepted or freed | a callback returning a static buffer; one returning a length past its allocation |
| Bounds | any cap is exceeded without an error | an infinite loop; a 1 GiB output; a `map` over a million elements |

## 12. Amendments to existing specs

| Spec | Change |
|---|---|
| KILN00 §5 | The core's "actions" and "scanners" become `exec` and `scan` steps. The core gains steps, hooks, combinators, artifacts and the memo, and still knows no language. |
| KILN00 §8 item 8 | For `exec` steps under qualified isolation, consumed upstream results are named by artifact digest. Legacy steps are unchanged. This needs a new KILN02 semantics version. |
| KILN00 §14 | The planner evaluates hooks and graph fragments (§4, §5), in stages where outputs decide the graph's shape. |
| KILN02 | A new domain tag and preimage for invocation keys, with golden vectors before code. |
| KILN07 | Its staged pipeline is this model. Its bitset adapter becomes the first Go language pack. Its "plugin loading and scheduling" is this document. |
| KILN00 §9.6 item 1 | The paths no action or plugin may reach include the memo, its delta and the CAS staging area. |
| KILN00 §11 | `toolchain` steps read the tool table: `mise.toml` and `toolchain-pins.json` until `code/kiln/TOOLS` lands, then `TOOLS`. |

These amendments become normative only when the owner accepts them.

## 13. Rollout

| Phase | What lands | Acceptance evidence |
|---|---|---|
| **0** | This specification | Review |
| **1: Contract** | `kiln.plugin-io/1`, `kiln.graph-fragment/1`, invocation keys in `code/packages/go/action-key` (KILN10), a local memo over the CAS | Golden vectors for every message and key; memo verification negative control |
| **2: Core in Go** | Steps, hooks, combinators and the Go SDK; `files`, `changelog-log`, `rule-expand` and the toolchain bridge (language-rules phase 1) as built-ins | Byte-identical cutoff on vectors: a `note`-only shard edit runs nothing downstream; a Python bump reaches every Python package |
| **3: stdio and the first non-Go SDK** | The stdio binding with captured execution; the Ruby SDK; one Ruby scan step | Ruby vectors equal Go vectors; tap-order, binding-parity, identity-claim and captured-execution controls trip |
| **4: WebAssembly** | ABI host, import validation, fuel metering and a memory maximum in `wasm-runtime`, panic recovery, NaN canonicalization, determinism sampling; one pure step compiled to WebAssembly | Same vectors on Linux, macOS and Windows, amd64 and arm64; forbidden-import and bounds controls trip |
| **5: libkiln** | The C ABI, `libkiln.h`, and a Ruby or Python program that embeds Kiln | The embedding drives a plan end to end; C ABI buffer and untrusted-embedding controls trip |
| **6: Language packs** | The Haskell pilot (build-tool-language-rules.md §10) as the first pack; a Twig pack using `map` for per-file compiles | A one-file Twig edit recompiles one file; identical bytes run nothing downstream |
| **7: Shared memo** | Trusted writes, CAS publication, sampling | A PR run reuses main's confined pure outputs |
| **8: Isolated steps keyed by digest** | The KILN00 §8 amendment, after owner acceptance | A rule reformat that expands identically re-runs no isolated test |

## 14. Non-claims and open questions

- **Cutoff on identical bytes only.** Nothing here skips a consumer whose
  inputs changed. Interface or contract cutoff stays paused (KILN00 §3,
  KILN-BACKLOG D0).
- **No cross-run reuse of `exec` products.** KILN00 §7.3 stands. Reusing a
  verified product from an earlier trusted run would be the largest saving.
  Whether to allow it is the owner's decision, and it would need
  reproducibility evidence per rule first.
- **The C ABI confines nothing.** It is for embedding, and an embedding
  process is never trusted.
- **Stdio confinement exists only where KILN00 §9.6 does** (Linux today).
  Elsewhere stdio plugins earn no shared memo and make a run untrusted.
- **Memo integrity is not a proof.** It rests on the trusted-writer boundary
  and determinism sampling. A malicious trusted writer is out of scope, as
  it is for the ledger.
- **Third-party plugins from outside this repository** are not in v1. The
  contract is designed so that they could be later.
- **Open: message encoding.** Canonical JSON is easiest to review; a
  length-prefixed binary is cheaper to verify. Phase 1 decides, with
  vectors.
- **Open: long-lived stdio plugins.** Process start-up per invocation is
  simple but slow for small steps. A persistent worker, like Bazel's, would
  need its own rules so that state cannot leak between invocations.

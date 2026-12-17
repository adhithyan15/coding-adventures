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
`serial`, `parallel`, `map`, `pipe` and `first`.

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
| `source` | Turns repository content into artifacts | Read access to exactly the matched tracked files, through `Source` | `files`; `changelog-log` |
| `toolchain` | Resolves a declared tool into a verified tool artifact | `Tools.Provide` for its declared names, plus the version probe | `python`; `ghc`; `twig` (built in this repo, KILN00 §11.1) |
| `exec` | Runs a tool in a work root on staged artifacts | KILN00 §9: a work root, declared tools, network only in a pinned `fetch` | compile; test; `latexmk`; a legacy BUILD front |
| `observe` | Receives events and writes reports | Read-only events; its outputs can never be inputs to another step | timing reports; PR summaries; coverage dashboards |

`derive` and `scan` are the **pure** kinds. `source` and `toolchain` are the
**observing** kinds. `exec` is the **effectful** kind. `observe` is
**outside the build**: nothing it does can change a key, a plan or an
output.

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
| `first` | In order until one returns a result | That result; later taps are not invoked | `SyncBailHook` |
| `event` | Independently, as `observe` steps | Nothing that can enter the build | `done`, `stats` hooks |

**Tap order is declared, never incidental.** Each tap has a `stage` integer
and a plugin name. Order is by `(stage, plugin name)`. Two taps at the same
stage on a `first` hook that both return a result is an error
(`KILN_HOOK_AMBIGUOUS`), so precedence is never accidental. Registration
order, load order and timing never matter.

**A hook's tap list is part of the key.** The ordered identities of the
plugins tapping a hook enter the key of every invocation that consumes that
hook's result. Adding a plugin that taps `expand` therefore changes the keys
of exactly the packages whose expansion it touched. Because of
byte-identical cutoff (§8.2), even those keys change only where the
expansion bytes actually changed.

### 4.2 The hooks

The initial catalogue follows a package from discovery to verdict. New
hooks are added by amending this table, with a changelog shard in the
`kiln-core` unit.

| Hook | Type | Input → output | What taps do |
|---|---|---|---|
| `discover` | `parallel` | tracked file listing → package candidates | Each language pack proposes the directories it recognizes |
| `claim` | `first` | a candidate → owning pack and rule | Decide which pack builds a directory; ambiguity is an error (build-tool-language-rules.md §7) |
| `declare` | `waterfall` | package → `kiln.declaration/1` | `changelog-log` replays the log; packs add derived inputs |
| `dependencies` | `parallel` | declaration → `kiln.deps/1` | Manifest scanners |
| `tools` | `parallel` | declaration → `kiln.tool/1` set | Toolchain resolution |
| `expand` | `waterfall` | declaration, deps, tools → graph fragment (§5) | The pack's rule produces the package's steps; later taps may add steps across every package |
| `render` | `first` | graph fragment, host → `kiln.front/1` | Legacy BUILD front rendering, on legacy hosts only |
| `step:before`, `step:after`, `run:done` | `event` | events → reports | Timing, summaries, dashboards |

**Cross-cutting plugins.** `expand` is where webpack-style customization
pays off. A plugin can tap `expand` at a late stage and add to *every*
package's graph without any language pack knowing about it. Examples:

- the capability analysis this repository requires (CLAUDE.md, items 17–19)
  as a test step on every package;
- a coverage gate; or
- a license or secret lint.

Today each of those would be edited into thousands of BUILD files or into
every build tool.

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
| `first(a, b, …)` | Use the first alternative whose preconditions hold; decided at plan time from artifacts, never from timing |

Fragments are artifacts themselves (`kiln.graph-fragment/1`), so the
expansion of a package is hashed and cached like everything else. A step
whose output decides the shape of later work (a scanner, or a `map` over
files a step generates) is resolved by evaluating the plan in stages, as
KILN00 §14 already does for scanners. The rule stays the same: nothing runs
before the planner has the graph it is going to run.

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

Language rules keep their tree, `code/kiln/rules/<name>/`
(build-tool-language-rules.md §3), with the same unit shape. A rule unit is
a `derive` step implemented as a rule file.

Plugin names follow the grammar of build-tool-language-rules.md §3.1, and
plugins are found by name, never by path.

### 6.2 Identity and changelog

A plugin's **identity** is the SHA-256 of a domain-separated frame over:

- `plugin.json`;
- `required_capabilities.json`;
- the implementation identity (§7);
- the identities of the plugins it depends on; and
- its schema versions.

The README, changelog and vectors are not part of it. A change to a
plugin's identity MUST add a shard to its `CHANGELOG.d/` (guard, §11). The
shard says what changed, why, and whether outputs change for existing
inputs.

## 7. Native APIs: one contract, four bindings

### 7.1 The contract

Everything that crosses between Kiln and a plugin is a canonical message
under one schema family, `kiln.plugin-io/1`:

- a handshake, in which the plugin states its ABI version and identity;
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
| **stdio protocol** | Kiln starts the plugin as a process and exchanges length-prefixed `kiln.plugin-io/1` frames over stdin/stdout | **The default for every language**: Ruby, Python, TypeScript, Twig. It needs only stdin and stdout, so even a brand-new language can implement it. | A separate process. Runs under the KILN05 sandbox where qualified; elsewhere with the authority of its kind's ceiling as far as the host can enforce it (§10) |
| **C ABI** (`libkiln`, built from Go with `-buildmode=c-shared`) | A host program loads `libkiln.so`, `.dylib` or `.dll` through its own FFI | Programs that *embed* Kiln: a Ruby or Python tool that builds a graph and runs it, and registers callbacks for its own steps | None. Callbacks run inside the host process with its full authority (§10) |
| **WebAssembly** | Run by this repository's `code/packages/go/wasm-runtime` | Pure steps (`derive`, `scan`) written in any language that compiles to WebAssembly, including Nib and, later, Twig | Full. Imports are limited to the ABI; fuel, memory and size are capped |

**Why stdio is the default, and not the C ABI.**

- A process boundary contains crashes.
- It can be sandboxed.
- It needs no FFI.
- It avoids a known limit of Go shared libraries: a process can hold only
  one Go runtime, and two Go-built shared libraries in one process do not
  mix.

The C ABI still matters, because it lets any language *drive* Kiln, not
just extend it. Both carry identical messages, so a plugin can move between
them without changing its steps.

### 7.3 The C ABI

The C surface is deliberately small. All data crosses as canonical message
bytes, so the C API never grows when the model grows:

```c
/* libkiln.h, ABI version 1 */
typedef struct { const uint8_t *ptr; size_t len; } kiln_bytes;

/* A step callback: request in, response out. The callback allocates the
   response with kiln_alloc; Kiln frees it. Returns 0, or nonzero on error. */
typedef int (*kiln_step_fn)(void *ctx, kiln_bytes request, kiln_bytes *response);

uint32_t   kiln_abi_version(void);
kiln_host *kiln_open(kiln_bytes config);                 /* NULL on error */
int        kiln_register(kiln_host *h, kiln_bytes plugin_json,
                         kiln_step_fn fn, void *ctx);
int        kiln_plan(kiln_host *h, kiln_bytes request, kiln_bytes *plan);
int        kiln_run(kiln_host *h, kiln_bytes plan, kiln_bytes *result);
uint8_t   *kiln_alloc(size_t len);
void       kiln_free(kiln_bytes b);
void       kiln_close(kiln_host *h);
```

Kiln copies every buffer it receives before the call returns, and never
keeps a pointer into the caller's memory. That is cgo's own rule, and it
makes lifetimes simple in every host language. Every buffer is bounded and
strictly decoded.

### 7.4 Language SDKs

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

1. the step kind and the providing plugin's identity (§6.2);
2. the canonical parameters;
3. each input artifact as `(role, schema, SHA-256)`, in role order;
4. the ordered tap identities of every hook whose result is consumed
   (§4.1);
5. for `source`: each matched file as `(path, kind, mode, SHA-256)`, sorted
   by path, as KILN02 §3.5 does for inputs;
6. for `exec`: everything KILN00 §8 lists for an action, except that
   consumed upstream results are named by artifact digest (§8.2);
7. the platform, **for `toolchain` and `exec` only**.

The binding (§7) is not part of the key: it changes how a step is loaded,
not what it computes. The vectors prove that. Pure invocations carry no
platform, so a `derive` or `scan` result computed on Linux is the same work
on Windows and macOS.

### 8.2 Pipelining by output digest

A consumer is keyed on the **digests of the artifacts it reads**, not on the
keys of the steps that produced them.

**Byte-identical outputs stop propagation:**

- Editing a change shard's `note` text: the replay yields the same
  declaration, so nothing downstream runs.
- Reformatting a rule without changing its expansion: the cheap
  `rule-expand` steps run for every package, which is how a rule change is
  still checked everywhere. Their outputs are identical, so no test runs.
- Recompiling one `.twig` file to identical bytes: nothing downstream runs.

**Upgrades travel exactly as far as they matter.** A Python bump changes
the `toolchain:python` artifact. Every step that consumes it gets a new
key, and nothing else does.

**This is not KILN00's paused dependency cutoff.** That cutoff skips a
consumer *whose inputs changed*, on the strength of an unchanged interface;
it stays paused. Here the consumer's inputs did not change. The result is
sound only where the consumer's key covers everything it can read:

| Step | Can it read outside its key? | Keyed on upstream by |
|---|---|---|
| `derive`, `scan` in WebAssembly or a pure built-in | No, by construction | artifact digest |
| `derive`, `scan` over stdio, under a qualified sandbox | No | artifact digest |
| `derive`, `scan` over stdio without a sandbox, or through the C ABI | Yes | artifact digest, but outputs are memoized **per host and per run only** (§8.3) |
| `source`, `toolchain` | Only what their key lists; built-in and reviewed | artifact digest |
| `exec` under qualified KILN05 isolation | No; declared inputs are complete | artifact digest (amends KILN00 §8 item 8) |
| `exec` with legacy authority, including rendered legacy fronts | Yes | **unchanged**: KILN03 keys and KILN04 traced manifests |

Purity is a *claim* that confinement makes good. Where nothing confines a
step, its claim earns no shared memo.

### 8.3 The memo

A memo record maps an invocation key to its output artifact digests. The
bytes live in the CAS (CAS02, KILN08). Memo records follow the ledger's
rules (KILN00 §10): strict canonical encoding, immutable segments,
tombstones, and shared writes **only from trusted runs**. A hit is used only
when every named artifact is present in the CAS and verifies on read.

- **Outputs of confined pure steps, `source` and `toolchain`** may be reused
  across runs and hosts.
- **Unconfined pure steps** (stdio with no sandbox, or the C ABI) are
  memoized for the current run on the current host only.
- **`exec` products** are not reused across runs. KILN00 §7.3 stands. An
  `exec` test still gets the ledger's existing pass skip.

**Determinism is tested, not assumed.** Trusted runs re-execute a sample of
pure memo hits and compare bytes. Conformance runs every plugin's vectors on
Linux, macOS and Windows, through every binding the plugin ships. A
mismatch quarantines that plugin identity: no memo writes, every invocation
runs, and the report names it.

A pure step's structured error is memoized like an output. An `exec`
failure is never memoized as a pass.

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
- the plain statement that rendered fronts keep legacy authority.

This document adds the frame they run in. It does not relax any of them.

## 10. Security

- **Ceilings are enforced by the host, never by a plugin's declaration.**
  - WebAssembly modules may import nothing outside the ABI; any WASI import
    is refused at load (`KILN_PLUGIN_FORBIDDEN_IMPORT`).
  - Pure built-ins take no host interfaces.
  - `source` steps get a `Source` view narrowed to matched, tracked files.
  - `toolchain` steps get `Tools.Provide` narrowed to declared names.
  - No parameter, artifact or dependency can widen a grant.
- **Be plain about what each binding confines.**
  - A stdio plugin is a process. Outside a qualified sandbox it has whatever
    the operating system gives that process, so Kiln starts it with a
    scrubbed environment, a private empty working directory, and only its
    message pipe. That is hygiene, not containment.
  - A C ABI callback runs inside its host program with that program's full
    authority. Kiln cannot confine it. That is why §8.3 gives unconfined
    steps no shared memo, and why §11 tests that this holds.
- **Plugins are executable authority, and plugin changes are visible.** The
  PR check lists every plugin whose identity changed, every hook whose tap
  list changed, and every invocation whose output changed because of them.
  For `render`, it shows the rendered diff (build-tool-language-rules.md
  §8). CODEOWNERS covers `code/kiln/plugins/` and `code/kiln/rules/`.
- **Cross-cutting taps are powerful.** A late `expand` tap can add a step to
  every package. A plugin that taps `expand` or `claim` MUST name, in
  `plugin.json`, which languages or packages it applies to. The PR check
  prints the number of packages each such tap touched.
- **Memo poisoning.** Only trusted runs write the shared memo. Hits require
  CAS presence and verification on read, and pure outputs are re-checked by
  sampling. This is defense in depth, not a proof (§14).
- **Resource bounds.**
  - Every pure invocation runs under fuel, memory and size caps.
  - Stdio plugins also get a wall-clock limit and an output cap.
  - Every message is bounded and strictly decoded, whatever the binding.

## 11. Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Plugin changelog | a plugin's identity changes without a new shard | change an implementation with no shard |
| Forbidden import | a WebAssembly plugin imports outside the ABI | import `fd_read`; import `clock_time_get` |
| Capability ceiling | a step declares more than its kind allows | a `derive` step declaring filesystem read |
| Tap order | a hook's result depends on load or finish order | load two plugins in both orders; finish two parallel taps in both orders |
| Ambiguous claim | two same-stage `first` taps both return a result without `KILN_HOOK_AMBIGUOUS` | two packs claiming one directory |
| Binding parity | a step's vectors differ between its bindings | a fixture step that behaves differently over stdio |
| Determinism | a pure step's re-run or cross-host vector differs | a fixture that mixes a counter into its output |
| Unconfined memo | an unconfined step's output is written to the shared memo | a C ABI `derive` callback on a trusted run |
| Cutoff soundness | a legacy `exec` step is skipped on identical upstream bytes alone, without its KILN03/KILN04 key matching | a legacy step whose only change is an undeclared read |
| Memo verification | a hit is used without CAS presence and verification | corrupt one CAS object; the hit must miss |
| Observe isolation | an `observe` output becomes an input | a step that declares an `observe` report as an input |
| Bounds | a pure step exceeds fuel, memory or size without an error | an infinite loop; a 1 GiB output |

## 12. Amendments to existing specs

| Spec | Change |
|---|---|
| KILN00 §5 | The core's "actions" and "scanners" become `exec` and `scan` steps. The core gains steps, hooks, combinators, artifacts and the memo, and still knows no language. |
| KILN00 §8 item 8 | For `exec` steps under qualified isolation, consumed upstream results are named by artifact digest. Legacy steps are unchanged. This needs a new KILN02 semantics version. |
| KILN00 §14 | The planner evaluates hooks and graph fragments (§4, §5), in stages where outputs decide the graph's shape. |
| KILN02 | A new domain tag and preimage for invocation keys, with golden vectors before code. |
| KILN07 | Its staged pipeline is this model. Its bitset adapter becomes the first Go language pack. Its "plugin loading and scheduling" is this document. |
| KILN00 §11 | `toolchain` steps read the tool table: `mise.toml` and `toolchain-pins.json` until `code/kiln/TOOLS` lands, then `TOOLS`. |

These amendments become normative only when the owner accepts them.

## 13. Rollout

| Phase | What lands | Acceptance evidence |
|---|---|---|
| **0** | This specification | Review |
| **1: Contract** | `kiln.plugin-io/1`, `kiln.graph-fragment/1`, invocation keys in `code/packages/go/action-key` (KILN10), a local memo over the CAS | Golden vectors for every message and key; memo verification negative control |
| **2: Core in Go** | Steps, hooks, combinators and the Go SDK; `files`, `changelog-log`, `rule-expand` and the toolchain bridge (language-rules phase 1) as built-ins | Byte-identical cutoff on vectors: a `note`-only shard edit runs nothing downstream; a Python bump reaches every Python package |
| **3: stdio and the first non-Go SDK** | The stdio binding; the Ruby SDK; one Ruby scan step | Ruby vectors equal Go vectors; tap-order and binding-parity controls trip |
| **4: WebAssembly** | ABI host, import validation, fuel and memory caps, determinism sampling; one pure step compiled to WebAssembly | Same vectors on Linux, macOS and Windows; forbidden-import control trips |
| **5: libkiln** | The C ABI, `libkiln.h`, and a Ruby or Python program that embeds Kiln | The embedding drives a plan end to end; unconfined-memo control trips |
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
- **The C ABI confines nothing.** It is for embedding and for trusted
  in-process steps.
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

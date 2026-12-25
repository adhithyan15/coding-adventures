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

**Roadmap:** [KILN18](KILN18-hermetic-verified-roadmap.md) places this
model on the path to a hermetic, VER-compliant Kiln. It also adds the
evidence hooks of §4.2 and the store interfaces behind §8.3.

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
3. **One plugin API, in Go, for now.** Plugins are Go packages compiled
   into Kiln (§7). Every step's inputs and outputs also have a canonical
   message form, `kiln.plugin-io/1`, used for keys, the memo and golden
   vectors. So bindings for other languages can be added later without
   changing a single step or hook (§7.5). A C ABI is not planned.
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
| `observe` | Receives a snapshot of a finished run's events and writes reports | Read-only events and a write-only report sink, passed as arguments; nothing else | timing reports; PR summaries; coverage dashboards |

`derive` and `scan` are the **pure** kinds. `source` and `toolchain` are the
**observing** kinds. `exec` is the **effectful** kind. `observe` is
**outside the build**: it runs after the build, on a redacted snapshot of
events. Its failure or timeout is reported and never fails the run. Its outputs can never be inputs to any step.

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
| `verify` | `parallel`, cross-cutting, additive | package graph → evidence steps | Add steps producing `kiln.evidence/1`: Warrant-generated tests, property and fuzz runs, proofs, capability audits (KILN18 §5). Same rules as `extend`: additive, scoped by the host, no edges into existing nodes. The core stamps each piece of evidence's subject and producer |
| `assure` | `series`, core-owned | evidence → VER01 assurance report | Fold evidence into the package's report |
| `gate` | `one`, core-owned, `required` | assurance report, policy → verdict | Fail closed. The policy is a keyed input artifact read from a protected ref, and names which producers may satisfy each claim (KILN18 §5.2) |
| `cutoff` | `one`, **reserved and disabled** | — | The future certificate-based dependency cutoff (KILN-BACKLOG D0). The core answers "no cutoff" and refuses taps. Enabling it takes a core code change and a KILN02 semantics bump, never a flag or configuration |
| `export` | `one` per format | planned graph → CI configuration | Exporters such as GitHub Actions YAML; generated files are reviewed, drift-checked and never committed by Kiln (KILN18 §5.3) |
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
KILN00 §14 already does for scanners. Only pure steps and core `source`
steps may decide the graph's shape. The plan is reported as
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
  plugin.json                steps, hooks tapped (with stages), schemas, Go constructor
  required_capabilities.json what each step needs, within its kind's ceiling
  README.md                  what it does, its parameters, examples
  CHANGELOG.d/_meta.md       sharded changelog
  vectors/                   golden inputs → outputs, for every step
  *.go, *_test.go            the implementation: one Go package (§7)
```

A **language pack** is a plugin that depends on other plugins and taps
`discover`, `claim`, `declare`, `dependencies`, `tools` and `expand` for its
language. The repository's packs live in `code/kiln/plugins/` like any other
plugin. Kiln's core ships with **no** language pack. It contains only the
generic plugins it needs to start (`files`, `changelog-log`, `rule-expand`)
and `toolchain` steps for tools in the tool table.

**Observing and effectful kinds are core-only.** Packs configure `source`,
`toolchain` and `exec` steps through parameters (patterns, tool names, argv,
declared inputs and outputs), and Kiln's core does the reading, resolving
and running. A plugin unit implements only `derive`, `scan` and `observe`
steps. The import check (§7.3) and the registry both enforce this.

Language rules keep their tree, `code/kiln/rules/<name>/`
(build-tool-language-rules.md §3), with the same unit shape. A rule unit is
a `derive` step implemented as a rule file.

Plugin names follow the grammar of build-tool-language-rules.md §3.1, and
plugins are found by name, never by path.

Until Kiln plans itself, the existing build tool builds these units. It
admits each directory exactly one level below `code/kiln/plugins/` as the Go
package `go/kiln-plugins/<name>`, with `go.mod` dependency edges.

### 6.2 Identity and changelog

A plugin's **identity** is the SHA-256 of a domain-separated frame over:

- `plugin.json`;
- `required_capabilities.json`;
- the **implementation identity**: the digest of the plugin's Go source,
  its in-repo Go dependencies, the `go.sum` module closure and the Go
  toolchain version (§7.4);
- the identities of the plugins it depends on; and
- its schema versions.

The README, changelog and vectors are not part of it. Identities are
computed from bytes, never pinned or bumped by hand.

A change to a plugin's identity MUST add a shard to its `CHANGELOG.d/`
(guard, §11). The shard says what changed, why, and whether outputs change
for existing inputs.

## 7. The plugin API: Go

### 7.1 Why Go only, for now

Plugins are Go packages compiled into the Kiln binary. One language, one
process and one build are the simplest thing that delivers the model: hooks,
combinators, hashing and the memo. Other bindings each bring real
complexity, and none of them is needed to prove the model:

- a C ABI brings cgo memory and threading rules, and the limit of one Go
  runtime per process;
- a stdio protocol needs a sandbox profile per host to make its claims
  true;
- WebAssembly needs fuel metering and memory limits that
  `code/packages/go/wasm-runtime` does not have yet.

The C ABI is dropped. Stdio and WebAssembly stay possible later through the
message contract (§7.5), each by its own spec.

### 7.2 The API

The SDK is `code/packages/go/kiln-plugin`. It is small, and every type in
it has a canonical message form in `kiln.plugin-io/1`:

```go
package kilnplugin

// An Artifact is immutable bytes with a role and a schema tag.
type Artifact struct {
    Role   string
    Schema string // e.g. "kiln.deps/1"
    Bytes  []byte
}

type Request struct {
    Step   string
    Params Params     // canonical, typed parameters
    Inputs []Artifact // in role order
}

type Response struct {
    Outputs []Artifact
}

// A PureStep is a derive or scan step. The request is all it gets.
type PureStep func(ctx context.Context, req Request) (Response, error)

// An ObserveStep reads a redacted event snapshot and writes reports.
type ObserveStep func(ctx context.Context, events Events, out ReportSink) error

// Plugin describes what a plugin provides. Describe must agree with
// plugin.json; Kiln checks it at start-up.
type Plugin interface {
    Describe() Description // steps, kinds, schemas, taps with stages
    Pure(step string) PureStep
    Observe(step string) ObserveStep
}
```

Graph fragments are built with combinators that produce
`kiln.graph-fragment/1`. The Twig example of §5 in Go:

```go
func expandTwig(ctx context.Context, req kilnplugin.Request) (kilnplugin.Response, error) {
    f := frag.Serial(
        frag.Tool("twig"),
        frag.Map(frag.Sources("src/**/*.twig"), frag.Exec("twig-compile")),
        frag.Exec("twig-link"),
        frag.Exec("twig-test"),
    )
    return frag.Respond(f)
}
```

`frag.Exec` describes a step for Kiln's core to run. It runs nothing
itself.

### 7.3 What makes a Go step pure: the import check

An in-process Go function cannot be sandboxed at run time. Purity is
therefore enforced statically, before Kiln is built, by an analyzer that
runs over every plugin unit's package and its in-repo dependencies. A
package fails if:

- it imports anything outside an allowlist of host-free standard packages
  (`bytes`, `context`, `errors`, `fmt`, `sort`, `slices`, `maps`,
  `strings`, `strconv`, `unicode/...`, `encoding/json`, `regexp`, `path`)
  plus the SDK and other plugin units. That excludes `os`, `io/fs`,
  `os/exec`, `net/...`, `syscall`, `time`, `math/rand`, `crypto/rand`,
  `runtime`, `reflect`, `unsafe`, `plugin` and `path/filepath`, whose
  behavior depends on the platform;
- it imports a third-party module;
- it contains any file other than `.go` and `_test.go`: no assembly, no
  `.syso`, no other linked objects;
- it uses cgo, `//go:linkname`, functions declared without a body, build
  constraint lines, or GOOS/GOARCH filename suffixes (`x_windows.go`,
  `x_arm64.go`). Each of those can make "pure" output depend on the
  platform;
- it calls a host-reaching function or method of an allowed package:
  `fmt.Print*`, `fmt.Fprint*` (which writes to Kiln's own streams), the
  `fmt.Scan*` family, `context.Context.Deadline` and `.Value`, or the
  `context.With*` constructors. Kiln passes pure steps a context that
  carries cancellation only;
- it formats with the `%p` verb, or formats a pointer, channel or function
  value with any verb, because addresses change from run to run;
- it starts goroutines or uses `select`, whose scheduling is
  nondeterministic;
- it declares a package-level variable of reference type (map, slice,
  pointer, channel, function or interface), or a package-level variable
  written after initialization;
- a step function writes to its receiver or to a variable it captured. Kiln
  constructs a fresh plugin value for every invocation, so no state
  survives from one invocation to the next, and the analyzer refuses the
  writes that would try;
- it uses floating point, which Go may compute differently on amd64 and
  arm64 because it permits fused multiply-add;
- it iterates a map in a function that produces output (by `range`, or
  through `maps.Keys`, `maps.Values` or `maps.All`), unless the keys are
  sorted first. This rule is a lint, backed by the determinism tests of
  §8.3.

This standard-library allowlist is transitional. VER00 §8.6.2 allows no
standard library above the runtime layer, so the list shrinks as in-repo
replacements pass their own rungs (KILN18 §7).

Pure steps are supported on 64-bit targets only, so `int` width and
`strconv.IntSize` are the same on every host that shares memo results.

**Where the analyzer runs.** It runs inside the build recipe of the Kiln
binary, and a violation fails that build. A separate CI check could be made
optional or skipped; a failing binary build cannot. Conformance and every
plugin's vectors also run under Go's race detector.

The analyzer also checks `required_capabilities.json`: a plugin unit
declares none, because none of its kinds may have any. That is this repo's
capability analysis (CLAUDE.md, items 17–19) applied to plugins.

**This is a check, not a sandbox.** At run time a plugin runs inside Kiln,
with Kiln's authority. The defenses add up rather than any one being
sufficient:

- the static analyzer;
- review, with CODEOWNERS on every plugin unit;
- determinism tests, by double runs, sampling and cross-host vectors;
- the trust rule: only Kiln binaries built from the default branch write
  shared state (§10).

§14 says so plainly.

### 7.4 Registration and identity

Kiln's `main` assembles its plugins explicitly, with no `init()`
self-registration and no global registry, as this repo's
dependency-injection rule requires. The list is generated when Kiln is
built, from the `plugin.json` of every unit under `code/kiln/plugins/`. It
is never hand-edited, so adding a plugin touches no shared file.

Each plugin's implementation identity is computed at that point from its Go
source, its in-repo dependencies, `go.sum` and the Go version. It is
embedded in the binary and checked against the running binary when Kiln
starts. The source is compiled into Kiln, so nothing a plugin runs is ever
loaded from the checkout at run time.

Rule files are the exception, because they are data. `rule-expand` reads
them from the run's single capture (build-tool-language-rules.md §3.5).
Their identity is the rule unit's identity plus `rule-expand`'s.

### 7.5 Later: other languages

`kiln.plugin-io/1` is the canonical form of `Request` and `Response`, and
the golden vectors are written in it. A later binding (an out-of-process
protocol for Ruby or Python, or WebAssembly for Nib and Twig) can carry
exactly these messages, so it needs no change to steps, hooks, keys or the
memo.

Such a binding needs its own spec. That spec must cover the binding's
identity, its confinement on each host, and its trust rules. The first
security review of this document listed what those must include: a sandbox
profile, captured execution, and identity verification.

## 8. Hashing, caching and pipelining

### 8.1 Invocation keys

An invocation key is the SHA-256, under a new KILN02 domain tag, of:

1. the core semantics version: the meaning of hooks, combinators and this
   preimage, bumped by hand and fixed by golden vectors;
2. the step kind, the **step name**, its declared output roles and schemas,
   and the providing plugin's identity (§6.2);
3. the Kiln core semantics and SDK identity, so that a change to how
   steps are invoked changes every key;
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

Pure invocations carry no implicit platform. A `derive` or `scan`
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
| `derive`, `scan` (Go, passing §7.3) | Its request only, by static check and review; determinism tested, not assumed | artifact digest |
| `source`, `toolchain` (core) | Only what their key lists | artifact digest; the toolchain probe runs on every use, memo hit or not |
| `exec` under qualified KILN05 isolation | Its declared inputs | artifact digest (amends KILN00 §8 item 8) |
| `exec` with legacy authority, including rendered legacy fronts | Anything | **unchanged.** KILN03 keys and KILN04 traced manifests, plus the three-part key of build-tool-language-rules.md §6: rendered bytes, rule identity and renderer identity. A toolchain bump that renders identical bytes still misses. |

### 8.3 The memo

A memo record maps an invocation key to its output artifact digests and its
**provenance**: the plugin identity and the run that produced it.
The bytes live in the CAS (CAS02, KILN08). The CAS, memo and ledger are each an
interface, with local, GitHub-cache, S3 and HTTP adapters and signed shared
records (KILN18 §6). Memo records follow the ledger's
rules (KILN00 §10): strict canonical encoding, immutable segments,
tombstones, and shared writes **only from trusted runs**. A hit is used only
when every named artifact is present in the CAS and verifies on read.

- **Shared across runs and hosts:** outputs of pure steps and of core
  `source` steps. Shared `toolchain` resolutions are reused only on a
  matching host fingerprint, and the probe still runs.
- **Never across runs:** `exec` products. KILN00 §7.3 stands. An `exec` test
  still gets the ledger's existing pass skip.

**Determinism is tested, not assumed.**

- The first shared write for a new plugin identity requires two executions
  with identical output.
- Trusted runs then re-execute a sample of pure memo hits.
- Conformance runs every plugin's vectors on Linux, macOS and Windows, on
  amd64 and arm64.
- A mismatch quarantines that plugin identity: no memo writes, and every
  invocation runs. Quarantine records are protected against rollback in
  the same way as ledger tombstones (KILN00 §10.5).

**Errors.** Only structured errors that a pure step returns itself are
memoized. Timeouts, size-limit errors, decode errors and recovered panics
are never memoized. An `exec` failure is never memoized as a pass.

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

- **Plugins have Kiln's trust, because they are Kiln.** A plugin is
  reviewed Go compiled into the binary. Its boundary is the static check of
  §7.3, review and CODEOWNERS, not a sandbox. So `code/kiln/plugins/` needs
  the same CODEOWNERS bar as Kiln's core, and KILN00's open question on
  core ownership now covers plugins too.
- **Only default-branch binaries write shared state.** Under KILN00 §10.2,
  only runs on the default branch are trusted. A PR that changes a plugin
  builds a Kiln binary containing that change, and that run is untrusted.
  It can read the shared memo and ledger, but it writes neither.
- **Kinds are enforced twice.**
  - The analyzer refuses host imports in plugin units (§7.3).
  - The registry refuses a plugin unit that declares a `source`,
    `toolchain` or `exec` step.
  - Core `source` steps get a `Source` view narrowed to matched, tracked
    files, and core `toolchain` steps get `Tools.Provide` narrowed to the
    declared names.
  - No parameter, artifact or dependency can widen a grant.
- **Cross-cutting taps cannot weaken a build.** `extend` is additive and
  scope-checked by the host, and `required` steps cannot be dropped (§4.2).
  The PR check lists, per package and per host:
  - every step a plugin added;
  - every test or gate step that was removed or shortened; and
  - the rendered diff for legacy fronts (build-tool-language-rules.md §8).
- **Plugin changes are visible.** The PR check also lists every plugin
  whose identity changed and every hook whose tap list changed. CODEOWNERS
  covers `code/kiln/plugins/` and `code/kiln/rules/`.
- **Observers see redacted events.** Events carry digests, step names,
  timings and verdicts. They never carry environment values, file contents
  or tool output, except where a policy names an output for a report.
  Observers run after the build, and they write only through the sink they
  are given.
- **Memo poisoning.** Only trusted runs write the shared memo. Hits require
  CAS presence and verification on read. Pure outputs are double-run
  before their first shared write and sampled afterwards. This is defense
  in depth, not a proof (§14).
- **Resource bounds.**
  - Every request and response is bounded and strictly decoded.
  - Planning caps fragment nodes, `map` width, nesting depth and stage
    count (§5).
  - Each pure step runs under a deadline, with panic recovery.
  - Go cannot stop a goroutine that ignores its context, or cap one
    goroutine's memory. So a step that overruns its deadline fails the
    whole run, and the result is not memoized. A runaway plugin can
    exhaust Kiln. Review and the determinism tests are the mitigation, as
    §14 records.

## 11. Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Plugin changelog | a plugin's identity changes without a new shard | change an implementation with no shard |
| Step name in key | two steps of one plugin share a key | two `scan` steps that differ only by name, on one input |
| Implementation identity | a change to a plugin's Go source, its in-repo dependencies, `go.sum` or the Go version leaves the key unchanged | change one line in a dependency of a plugin |
| Pure imports | a plugin unit's package violates §7.3 | import `os`; import `time`; use `unsafe`; add a `//go:linkname`; add a `.s` or `.syso` file; add a `//go:build windows` line; add an `x_windows.go` file; call `fmt.Println`; use `ctx.Deadline()`; format with `%p`; start a goroutine; use a `float64`; declare a package-level map |
| Invocation state | a pure step's output depends on earlier invocations, or a data race is possible | a step that increments a receiver field; one that caches into a captured map; the race detector over the vectors |
| Kind ownership | a plugin unit declares or implements a `source`, `toolchain` or `exec` step | a pack declaring a `toolchain` step |
| Registration | the plugin list is hand-edited, or `Describe()` disagrees with `plugin.json` | a plugin whose `Describe()` adds an undeclared tap |
| Determinism | a pure step's double-run, re-run or cross-host vector differs | a fixture that ranges over a map unsorted; one using `slices.Collect(maps.Keys(m))` unsorted; one that mixes a counter into its output |
| Error memo | a timeout, limit, decode error or recovered panic is memoized | time out a pure step on one host; the next host must re-run it |
| PR binaries | an untrusted run writes the shared memo or ledger | a PR that changes a plugin and runs on a PR branch |
| Tap order | a hook's result depends on load or finish order | load two plugins in both orders; finish two parallel taps in both orders |
| Ambiguous claim | two taps on a `one` hook both answer, at any stages, without `KILN_HOOK_AMBIGUOUS` | two packs claiming one directory at different stages |
| Additive extend | an `extend` tap removes or changes a node, adds an edge into one, or touches a package outside its scope | a tap returning a fragment without the package's test step; a tap answering for an undeclared package; a tap adding an input to an existing test |
| Owning pack | a non-owning, non-built-in plugin's tap runs on `declare`, `dependencies`, `tools` or `expand` | a foreign `declare` tap that drops a test input |
| Required steps | a fragment omits a `required` step | an owning pack's rule that drops the capability gate |
| Host toolchain | a host-provided toolchain resolution is reused on a different fingerprint, or without the probe | reuse a resolution on a different runner image |
| Legacy key | a legacy front is skipped after a toolchain bump that renders identical bytes | bump `python` only; every Python legacy test must miss |
| Cutoff soundness | a legacy `exec` step is skipped on identical upstream bytes alone | a legacy step whose only change is an undeclared read |
| Memo verification | a hit is used without CAS presence and verification | corrupt one CAS object; the hit must miss |
| Observe isolation | an observer's output becomes an input, or an observer affects the build | a step declaring an `observe` report as input; an observer that writes a tracked file |
| Bounds | any cap is exceeded without an error | an infinite loop; a 1 GiB output; a `map` over a million elements |
| Evidence producer | evidence from a producer the gate policy does not name satisfies a claim | a cross-cutting `verify` tap emitting "capability audit: pass" for every package |
| Evidence subject | evidence counts for inputs its invocation did not consume | a step whose claim names an artifact it never read |
| Gate policy key | a memoized verdict survives a policy change | tighten the policy; the next run must re-gate |
| Cutoff disabled | a tap on `cutoff` registers, or the planner's skip path reads the hook | a plugin tapping `cutoff`; a configuration value that tries to enable it |

## 12. Amendments to existing specs

| Spec | Change |
|---|---|
| KILN00 §5 | The core's "actions" and "scanners" become `exec` and `scan` steps. The core gains steps, hooks, combinators, artifacts and the memo, and still knows no language. |
| KILN00 §8 item 8 | For `exec` steps under qualified isolation, consumed upstream results are named by artifact digest. Legacy steps are unchanged. This needs a new KILN02 semantics version. |
| KILN00 §14 | The planner evaluates hooks and graph fragments (§4, §5), in stages where outputs decide the graph's shape. |
| KILN02 | A new domain tag and preimage for invocation keys, with golden vectors before code. |
| KILN07 | Its staged pipeline is this model. Its bitset adapter becomes the first Go language pack. Its "plugin loading and scheduling" is this document. |
| KILN00 §9.6 item 1 | The paths no action may reach include the memo, its delta and the CAS staging area. In-process plugins are bounded instead by §7.3 and review. |
| KILN00 §11 | `toolchain` steps read the tool table: `mise.toml` and `toolchain-pins.json` until `code/kiln/TOOLS` lands, then `TOOLS`. |

These amendments become normative only when the owner accepts them.

## 13. Rollout

| Phase | What lands | Acceptance evidence |
|---|---|---|
| **0** | This specification | Review |
| **1: Contract** | `kiln.plugin-io/1`, `kiln.graph-fragment/1`, invocation keys in `code/packages/go/action-key` (KILN10), a local memo over the CAS | Golden vectors for every message and key; memo verification negative control |
| **2: Go core and SDK** | Steps, hooks, combinators, `code/packages/go/kiln-plugin`, the §7.3 analyzer, generated registration; `files`, `changelog-log`, `rule-expand` and the toolchain bridge (language-rules phase 1) | Byte-identical cutoff on vectors: a `note`-only shard edit runs nothing downstream; a Python bump reaches every Python package; every §11 guard has a passing negative control |
| **3: Language packs** | The Haskell pilot (build-tool-language-rules.md §10) as the first pack; a Twig pack using `map` for per-file compiles | A one-file Twig edit recompiles one file; identical bytes run nothing downstream |
| **4: Shared memo** | Trusted writes, CAS publication, sampling | A PR run reuses main's pure outputs; a corrupted object is a miss |
| **5: Isolated steps keyed by digest** | The KILN00 §8 amendment, after owner acceptance | A rule reformat that expands identically re-runs no isolated test |
| **Later** | Bindings for other languages, each with its own spec (§7.5) | That spec's own evidence |

## 14. Non-claims and open questions

- **Cutoff on identical bytes only.** Nothing here skips a consumer whose
  inputs changed. Interface or contract cutoff stays paused (KILN00 §3,
  KILN-BACKLOG D0).
- **No cross-run reuse of `exec` products.** KILN00 §7.3 stands. Reusing a
  verified product from an earlier trusted run would be the largest saving.
  Whether to allow it is the owner's decision, and it would need
  reproducibility evidence per rule first.
- **Go plugins are not sandboxed.** Purity rests on the static check,
  review and determinism tests (§7.3). A malicious plugin that passed
  review could read the host or exhaust Kiln. The trust rule limits what
  it could write to runs on the default branch.
- **Plugins are written in Go only, for now.** A Ruby or Python engineer
  cannot write a step without Go until a later binding lands (§7.5).
- **Memo integrity is not a proof.** It rests on the trusted-writer boundary
  and determinism sampling. A malicious trusted writer is out of scope, as
  it is for the ledger.
- **Third-party plugins from outside this repository** are not in v1. The
  contract is designed so that they could be later.
- **Open: message encoding.** Canonical JSON is easiest to review; a
  length-prefixed binary is cheaper to verify. Phase 1 decides, with
  vectors.
- **Open: plugins outside the Kiln module.** Generated registration
  compiles every unit into one binary. Whether plugin units should instead
  be separate Go modules, built into Kiln by the build itself, is decided
  in phase 2.

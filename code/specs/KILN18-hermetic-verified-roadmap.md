# KILN18 — The road to a hermetic, verified, portable Kiln

**Status:** Draft for review. This is a roadmap. It fixes the destination,
the order of work and the extension points. Each phase lands through its own
child spec or backlog item, and nothing here is active until then.

**Builds on:**
- [KILN00](KILN00-kiln-build-system.md), the design;
- [KILN17](KILN17-plugin-pipeline.md), plugins, hooks and steps;
- [VER00](VER00-verified-shipping-program.md), the Verified Shipping
  Program;
- [VER01](VER01-assurance-report.md), the assurance report;
- [CAS02](CAS02-reusable-verified-object-store.md), the verified object
  store;
- [KILN-BACKLOG](KILN-BACKLOG.md), the current queue;
- CLAUDE.md items 16–19 (dependency injection, host services behind
  interfaces, least authority, defense in depth).

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

---

## 1. Where we are going

Kiln becomes a Go build tool that:

1. **builds hermetically.** Every action sees exactly its declared inputs,
   tools and environment, on every supported host, and a result is trusted
   only where that is enforced (§4);
2. **takes new kinds of work as plugins.** Warrant evidence, proofs,
   reports and gates are plugins, and adding them needs no redesign (§5);
3. **can use any cache store.** Local directories, GitHub's cache, S3 or an
   HTTP server sit behind one interface, and a store is never trusted for
   anything it could forge (§6);
4. **meets every VER00 requirement that applies to a Go program** (§7).
   Every host service is reached through generated, narrow capability
   interfaces that are injected at `main` (§3); and
5. **is tested, fuzzed and bounded on every platform.** Its logic runs
   against a simulated host in unit, property and fuzz tests on Linux,
   macOS and Windows, on amd64 and arm64, and every operation on hostile
   input has declared, enforced bounds (§8).

**The starting point, measured.** These are rough grep counts over non-test
code:

| | Kiln (`code/programs/go/kiln`) | build-tool (`code/programs/go/build-tool`) |
|---|---|---|
| Size | 179 files, about 55,000 lines | 46 files, about 29,000 lines |
| Direct filesystem calls | 223 | 148 |
| `exec.Command` | 15 | 15 |
| `time.*` | 58 | 7 |
| Environment reads | 29 | 8 |
| Files importing `syscall`, `unix` or `unsafe` | 37 | 3 |
| Goroutine launches | 21 | 1 |
| `required_capabilities.json` | yes, with three `*` wildcard targets | none |
| Generated capability module | no | no |
| Tests touching the real host (`t.TempDir`, `exec`) | 377 and 98 | 337 and 64 |
| Third-party modules | — | `golang.org/x/text` |

The build tool predates VER, and VER00 says itself that VER is a target
policy, not yet enforced. The Go tooling VER relies on is also incomplete:

- `capability-cage-generator` bakes the manifest into constants but emits
  no narrow interfaces or sealed handles.
- `capability-cage` keeps a process-global `defaultBackend`, swapped with
  `WithBackend`. That is exactly the runtime switch VER00 §6.1 forbids.
- Go has no simulated host. VER02, VER03 and VER17 are deferred.
- The Go analyzer `ca-capability-analyzer` exists, but no Go BUILD file
  runs it as a gate.

This roadmap therefore includes the shared Go foundations, not just Kiln's
own changes.

**Decision: retire build-tool rather than retrofit it.** Retrofitting
29,000 lines that run BUILD lines through `sh -c` would cost about as much
as finishing Kiln, which is the destination anyway (KILN-BACKLOG X0).
Until it retires:

- build-tool gets a `required_capabilities.json`, and a ratchet (§3.4) so
  that its direct host calls never increase;
- new logic that the build-tool specs call for is written as VER-compliant
  Go library packages, which build-tool and Kiln both consume. This covers
  [`build-tool-package-inputs.md`](build-tool-package-inputs.md) and
  [`build-tool-language-rules.md`](build-tool-language-rules.md): log
  replay, derivations, rule expansion, the toolchain probe. None of that
  work is thrown away when build-tool retires.

## 2. Principles

1. **Only `main` holds authority.** Everything below `main` receives
   capabilities as arguments (VER00 §8.6.4).
2. **One interface, two backends.** Each host service has a real backend
   and a simulated backend behind the same generated interface. The
   simulated backend is compiled out of the shipped binary: no flag,
   environment variable or configuration selects it (VER00 §6.1).
3. **Deny by default.** Code names only its generated module, in-repo
   packages and the Go core allowlist (VER00 §8.6.2).
4. **Bounded by declaration.** Every operation on hostile input has
   `terminates`, `steps`, `heap`, `depth` and `output` bounds, enforced as
   `rejects` clauses. Bounds are not assumptions, and they are never sized
   from measured medians (VER00 §7.4).
5. **Not live is not pass.** Every rung, hermeticity level and host
   qualification that is missing is reported as missing (VER00 §3).
6. **A ratchet, not a rewrite.** Each phase lowers a measured count, such as
   direct host calls, wildcard grants or tests touching the real host, and a
   gate stops the count rising again.

## 3. Capabilities, injection and the simulated host

### 3.1 The layers

```
cmd/kiln (main)        the only package holding host authority. Builds sealed
  │                    capability handles from the generated module and injects them.
  ▼
generated module       one narrow interface per declared capability, scoped to its
(VER23b, §3.2)         exact target. Real backend → the Go runtime layer;
  │                    simulated backend → sim-host (tests only).
  ▼
kiln core libraries    planner, keys, memo, ledger, scheduler, executor front, stores.
  │                    Take capabilities as arguments. No ambient host access.
  ▼
plugins (KILN17)       pure: no capabilities at all.
```

**Kiln's ports.** Each is a narrow interface, injected at `main`. Every
target is exact, never `*` (CLAUDE.md item 18).

| Port | Narrowest grant |
|---|---|
| `SourceTree` | Read tracked files under the checkout root, through descriptor-relative no-follow opens |
| `Git` | Run one pinned `git` binary, by path and digest, with schema-checked arguments |
| `WorkRoots` | Create, populate and remove private directories under one Kiln-owned root |
| `Exec` | Run declared tools inside a work root, through the sandbox port |
| `Sandbox` | The per-host isolation primitive (§4.2) |
| `Tools` | Fetch, verify and unpack pinned tool archives into the tool store |
| `Stores` | The CAS, memo and ledger backends (§6) |
| `Clock` | Monotonic time for deadlines; wall time only for ledger provenance stamps |
| `Env` | Read the named variables of `Host` detection, nothing else |
| `Report` | Write the plan, results and receipts to the streams named on the command line |

### 3.2 A Go generator that narrows (VER23b)

Kiln is the pilot consumer of a new child spec, **VER23b — Go effect
modules**. It does for Go what VER23a does for Rust. It upgrades
`capability-cage-generator` to emit, from `required_capabilities.json`:

- one Go interface per declared capability, with only the operations
  declared, scoped to the declared target;
- **sealed handles.** A handle is constructed only through a token private
  to the generated module. It cannot be forged, serialized or widened back
  to its parent. Attenuation (a subdirectory, a read-only view) yields a
  new, narrower handle;
- a real backend that uses descriptors rather than path prefixes
  (`openat2` with `RESOLVE_BENEATH` on Linux; no-follow component walks
  elsewhere), and process launch by pinned absolute path and digest with
  `--` before arguments;
- a simulated backend, in a package that only `_test.go` files import.

`capability-cage`'s global `defaultBackend` and `WithBackend` are retired
for every consumer of VER23b. The VER gate regenerates the module and
diffs it against the committed copy.

### 3.3 A Go simulated host

The simulated host is `code/packages/go/sim-host`. It is the Go lane of
VER02, VER03 and VER17, built because Kiln needs it first. It provides:

- a virtual clock;
- an in-memory filesystem with descriptor semantics, links and modes;
- simulated processes with scripted exit, output and kill;
- seeded randomness; and
- fault plans as data (VER00 §6.2): `fs.error(ENOSPC)`, a torn write, a
  killed child, the clock jumping backwards, a store timeout, a corrupt
  blob.

It is a library, so it follows the same rules as everything else.

**Compiled out, provably.** A release check inspects the shipped Kiln
binary's symbol and module tables and fails if `sim-host`, or any
fault-plan hook, is linked in.

### 3.4 The ratchet

From the phase that introduces it (§9, phase K2), the Kiln binary's build
fails if any of these rises above the last committed baseline:

- direct host-API calls outside `main` and the generated backends;
- wildcard grants;
- files importing `syscall`, `unix` or `unsafe` outside the native layer
  (§7, row 12);
- tests that touch the real host outside the integration tier.

The counts come from `ca-capability-analyzer`, which becomes a failing step
in Kiln's own build. Lowering a baseline is an ordinary commit. Raising one
needs the reviewed exemption process of VER00 §9.2.

## 4. The hermeticity ladder

### 4.1 Levels

Each package's report says which level it reached on each host. A level
counts only on a host where its enforcement is qualified (KILN00 §9.6
item 5: no enforcement, no trust).

| Level | Meaning | Enforced by | Evidence |
|---|---|---|---|
| **H0 · legacy** | Runs in place with ambient authority | nothing | none; today's state for most packages |
| **H1 · declared** | Every input, tool and environment variable is declared. Undeclared reads are found by tracing. | package-inputs and language-rules specs; KILN04 traces; toolchain probe | traced read sets equal the declarations; the environment is scrubbed to an allowlist |
| **H2 · isolated** | Each action runs in a private work root containing only its declared inputs and tools. The network is available only in a pinned `fetch`. | `Sandbox` port, qualified per host (§4.2) | negative controls: an undeclared read, a write outside the work root, and a connection all fail |
| **H3 · sealed toolchain** | Every tool is a Managed download, verified by digest; no host-provided tools; SDK closures are complete | KILN00 §11, KILN16, KILN-BACKLOG N2x | the host fingerprint drops out of the key; the same key on two runner images gives the same result |
| **H4 · reproducible** | Every rule's outputs are bit-for-bit identical across two builds on different hosts | double builds per rule, sampled in CI | a reproducibility report per rule. That evidence is what the owner needs before deciding on cross-run product reuse (KILN00 §7.3, KILN17 §14) |
| **H5 · observed** | Actions' observed effects equal their declared effects | VER22 box; KILN04 traces cross-checked against declarations | the VER00 §8.5.7 three-way cross-check passes |

### 4.2 Isolation per host

| Host | Primitive | Status |
|---|---|---|
| Linux amd64 | Namespaces and a dedicated user (KILN05) | Qualified for the native profile; legacy traced actions per KILN00 §9.6 |
| Linux arm64 | Same primitives | Needs qualification |
| macOS | A per-action VM, or the system sandbox profile mechanism, whichever passes the §4.1 H2 negative controls | Not live |
| Windows | Job objects, restricted tokens and AppContainer | Not live |

On a host whose primitive is not qualified, runs are untrusted and the
report says `H2: not-live`. The `Sandbox` port has the same interface
everywhere. Qualifying a host is an adapter plus its negative controls;
nothing above the port changes.

## 5. Extension points: adding Warrant and others without redesign

KILN17's hooks and step kinds are the extension mechanism. This section
fixes the slots that later work will use, so that adding that work never
changes the pipeline's shape.

### 5.1 Evidence is an artifact

`kiln.evidence/1` is a schema for one piece of assurance evidence:

- the **subject**, as the digests of the artifacts it is about (source,
  products, contracts);
- the **claim** it supports, and its **rung** (E0–E6, VER00 §3);
- the identity of the tool or plugin that produced it, including the
  verifier's version;
- the **verdict**: `pass`, `fail` or `not-live`; and
- for proof evidence, the digest of a certificate (DRAT, a Lean proof term,
  or a VER32 interchange object) that can be checked independently.

Evidence is produced by ordinary steps, and so it is keyed, memoized and
pipelined like anything else (KILN17 §8). Changing the source, the
contract, the verifier or its profile changes the subject or the tool
identity. Old evidence then simply stops matching. That is the
invalidation KILN-BACKLOG C1b asks for.

### 5.2 Hooks added to KILN17

| Hook | Type | What taps do |
|---|---|---|
| `verify` | `parallel`, cross-cutting, additive | Add evidence-producing steps to a package. Examples: Warrant-generated tests (VER04, VER04h), property runs (VER05), fuzz campaigns (VER06), bounded SAT proofs (VER19), capability audits (VER08), VER22 observed-effect scenarios |
| `assure` | `series`, core-owned | Fold a package's evidence into its VER01 assurance report, as a `derive` step |
| `gate` | `one`, core-owned | Decide pass or fail from the assurance report. A `required` step (KILN17 §4.2) that fails closed. Its policy is read from a protected ref (VER00 §9.2.1) |
| `cutoff` | `one`, **reserved and disabled** | The future certificate-based dependency cutoff (KILN-BACKLOG D0, C1a–C1c). Defined now so it needs no new slot later. Until an owner-accepted spec enables it, the core answers "no cutoff" for every package and refuses any tap |

Warrant enters as plugins on these hooks:

- the Warrant compiler is a `derive` step, from `.warrant` files to
  generated tests and properties;
- running those is an `exec` step on `verify`;
- proof checkers produce `kiln.evidence/1` with certificates.

None of this touches the planner, keys, stores or scheduler.

**Observers cannot gate.** KILN17's `observe` steps never fail a run. Gates
are therefore `required` steps on `gate`, never observers, and the
assurance report is a step output, never a side effect.

### 5.3 Other kinds of work

The same pattern covers the rest:

- documentation sites and generated reports are `derive` and `exec` steps;
- release packaging is an `exec` step behind a `gate`;
- the responsive-page checks of PF02 are `verify` taps.

A new kind of work that cannot be written as steps on the existing hooks
needs a new hook. That is a reviewed amendment to KILN17 §4.2, with a
changelog shard. It is never a change to the core's data model.

## 6. Stores: local, remote and anything else

### 6.1 Three stores, one shape

Kiln keeps three kinds of state:

- **CAS:** bytes by digest (CAS02);
- **memo:** invocation key → artifact digests (KILN17 §8.3);
- **ledger:** key → passed (KILN00 §10).

Each is an interface with a small, fixed set of operations: `Get`, `Has`,
`Put` and batch variants. Adapters implement it. CAS02's pure contract
already separates the store's logic from its filesystem backend, so this is
the same split applied three times.

| Adapter | Use | Capability it needs |
|---|---|---|
| Directory | local runs; today's ledger | `fs` on one directory |
| GitHub cache | CI snapshots, as KILN00 §13 does today | one composite action outside Kiln; Kiln sees a directory |
| S3-compatible object store | team or CI remote cache | `net.connect` to one configured endpoint, plus one injected credential handle |
| HTTP | any server implementing a small documented protocol | `net.connect` to one endpoint |
| Tiered | local first, then remote | the union of its members' grants, and nothing else |

Adapters are injected at `main` from configuration. The core never names an
adapter. Credentials arrive as sealed handles from `main`, never from
environment reads in the core. The `Env` port does not include them.

### 6.2 What a remote store is trusted for

- **CAS bytes need no trust.** Every object is verified against its digest
  on read (KILN08). A remote store can withhold or corrupt bytes, but it
  cannot pass off forged bytes; a corrupt read is a miss.
- **Memo and ledger records are claims, so they are signed.** A record
  written to a shared store carries a signature from the trusted writer.
  That writer is a key available only to trusted runs, such as a
  short-lived identity issued to default-branch CI. Readers verify against
  a public identity committed on the base branch. An unsigned, wrongly
  signed or expired record is a miss. This puts KILN00 §10.2 and VER00
  §9.2.1 ("only trusted CI writes the cache") into the record itself, so
  that trust no longer depends on who can write to the bucket.
- **Availability never weakens correctness.** A remote that is slow,
  failing or unreachable is a miss, within a declared timeout and retry
  budget. A run never fails because a cache was down, unless configuration
  requires the remote.
- **Bounds.** Object size, records per response, response bytes,
  concurrency and total transfer per run are all declared and enforced.
  Responses are strictly decoded.
- **Contents.** The ledger stays hashes-only. The memo and CAS hold
  artifact bytes (declarations, expansions, rendered fronts, later
  products), which may be source-derived. Each adapter therefore declares
  its confidentiality, and a public bucket requires an explicit
  configuration flag.
- **Remote execution** stays out of scope (KILN00 §3). The `Exec` port does
  not preclude it.

## 7. VER00 compliance, requirement by requirement

| # | Requirement (VER00) | Kiln deliverable | Phase |
|---|---|---|---|
| 1 | Closure gate (§1, §9.2) | Kiln's shipped closure is Kiln plus in-repo packages. build-tool's `golang.org/x/text` does not follow Kiln; any third-party module needs the §9.2 exemption and a hash pin | K1 |
| 2 | A lane per tool (§2.1) | Kiln consumes the Go lane (unit, property, fuzz, chaos, microbenchmarks, simulated host, Warrant backend, analyzer) and is its first full consumer | K1–K5 |
| 3 | Evidence ladder (§3) | Kiln's own report lists its E0–E5 rungs; `not-live` is never `pass` | K5 |
| 4 | Test tiers (§5) | Unit, property and fuzz tests run against `sim-host` only. A unit test that reaches the real host fails with `CapabilityViolationError`. Integration tests run in a temporary sandbox with per-scenario timeouts. The 377 and 98 host-touching tests are migrated or moved to the integration tier, by ratchet | K3 |
| 5 | Simulated host (§6.1) | `sim-host` (§3.3), compiled out and proven absent | K1 |
| 6 | Fault plans and chaos (§6.2, §6.4) | Kiln-specific plans: `ENOSPC` while writing the CAS; a torn ledger segment; a killed tool; the clock moving backwards; a git failure; a store timeout or corrupt blob; a sandbox setup failure | K3 |
| 7 | Unit tests (§7.1) | TF00 vocabulary; Warrant examples where Warrant specs exist | K3 |
| 8 | Property tests (§7.2) | `test-bootstrap/pbt`, covering: order-independence of log replay; tap-order independence; combinator laws; key injectivity over component changes; memo round-trip; tiered-store equivalence | K3 |
| 9 | Fuzzing (§7.3) | `test-bootstrap/fuzz` over every decoder of hostile input (below), with deterministic step budgets and crashes kept private until triaged | K3 |
| 10 | Bounds (§7.4) | One `limits` package names every bound, each with a `rejects` clause and a negative control | K3 |
| 11 | Declared assumptions (§7.5.2) | Hostile by default: BUILD and rule files, change shards, tool tables, git output, plugin messages, graph fragments, store responses, the environment | K3 |
| 12 | The assumed subset (§7.5.3, §7.5.4) | The 37 files using `syscall`, `unix` or `unsafe` are confined to one native sandbox layer, labelled `not-yet-provable` until a native proof (§8.3). Everything else stays inside the subset | K2 |
| 13 | Go race freedom (§8.2) | `-race` on every test. Concurrency is restricted to one scheduler package with one worker-pool abstraction; KILN17 plugins have none. The race-freedom discharge comes from VER15's Go spec | K2–K3 |
| 14 | Capability audit, VER08 (§8.1) | Exact targets with no wildcards; the analyzer fails Kiln's build on under-declaration; the effective set covers the whole closure; a new capability at release needs approval against the baseline | K2 |
| 15 | Observed capabilities, VER22 (§8.5) | Kiln's integration scenarios run in the box, and static, declared and observed effects are cross-checked | K6 |
| 16–18 | Generated modules, deny by default, capabilities as arguments (§8.6.1–§8.6.4) | VER23b (§3.2); `main` is the sole authority; sealed handles; no shared mutable globals | K1–K2 |
| 19 | Dependency injection and narrow interfaces (CLAUDE.md 16–19) | Kiln's ports (§3.1). A missing binding fails before use, never falling back to the host. Contract tests reject sibling and parent resources and widening attempts | K2 |
| 20 | Ship gate, VER01 (§9) | `kiln assure` writes the per-package report; public symbols without claims are listed; coverage floors are 80% for Kiln's program and 95% for its libraries; the judge runs from a protected ref | K5 |

**Decoders to fuzz:**

- the KILN01 BUILD and rule parser;
- change-shard JSON;
- `kiln.plugin-io/1` and `kiln.graph-fragment/1`;
- ledger, memo and CAS segment formats;
- tool tables (`mise.toml`, `toolchain-pins.json`, later `TOOLS`);
- `git` output parsers;
- the tsconfig, Cargo and Cabal readers in derivations;
- every remote store response.

**Go's standard library.** VER00 §8.6.2 puts no standard library above the
runtime layer. KILN17 §7.3 currently allows a short list of host-free
standard packages in pure plugins. That list is transitional: as in-repo
replacements for strings, JSON, regular expressions and Unicode pass their
own rungs, the allowlist shrinks to VER00's Go core allowlist.

## 8. Portable, tested and bounded everywhere

- **The matrix.**
  - Unit, property and fuzz tiers run on Linux, macOS and Windows, on amd64
    and arm64. Because they use `sim-host` only, they are fast, and they
    behave identically on every host.
  - The integration tier runs on each host against its real backends and
    its qualified sandbox.
  - Golden vectors (keys, messages, plans) are byte-identical on every
    host.
- **Continuous fuzzing.** Scheduled campaigns run per decoder. Seeds and
  crashes stay private until triaged (VER00 §7.3). Every fixed crash
  becomes a regression vector.
- **Deterministic budgets.** Timeouts and caps come from declared budgets
  and step counts (`test-bootstrap/fuzz`'s `Tick` and `Reserve`), never from
  measured medians. Benchmarks gate on deterministic counts, not wall-clock
  time (VER00 §7.4.3).
- **Replayability.** Every randomized test records its seed, and the
  simulated scheduler makes concurrency bugs reproducible.

## 9. Phases

Each phase has its own child spec or backlog item, lands in small PRs, and
ratchets a measured count.

| Phase | What lands | Done when |
|---|---|---|
| **K0** | This roadmap | Review |
| **K1 · Go foundations** | VER23b (narrowing generator, sealed handles); `sim-host` with fault plans; the compiled-out check; the closure audit of Kiln | Kiln's `main` builds one real port (`SourceTree`) from the generated module, and its tests run it on `sim-host` with the sim proven absent from the binary |
| **K2 · Kiln behind ports** | Every §3.1 port; `main` as sole authority; wildcards removed; the native sandbox layer isolated; the ratchet and analyzer in Kiln's build | Direct host calls outside `main`, the generated backends and the native layer are zero |
| **K3 · Evidence in Kiln's own tests** | Test-tier migration; property and fuzz suites over §7's list; the `limits` package; `-race` everywhere; Kiln-specific fault plans | Unit, property and fuzz tiers pass on all six host and architecture combinations; coverage at or above the floors |
| **K4 · Plugins and stores** | KILN17's core and SDK, written to this standard from the first commit; the CAS, memo and ledger interfaces; directory, GitHub and S3 adapters; signed records | A PR run reuses signed memo records from main through a remote store; an unsigned record is a miss; a store outage is a miss |
| **K5 · Assurance** | `verify`, `assure` and `gate` hooks; `kiln.evidence/1`; `kiln assure`; Warrant plugins for the packages that have Warrant specs | Kiln's own assurance report has no `not-live` rung it could make live |
| **K6 · Hermeticity** | H1 for every migrated language; H2 qualified on Linux arm64, then Windows and macOS; H3 by moving tools to Managed downloads; H4 reports; H5 via VER22 | Per-host ladder status in every report; each qualified level has passing negative controls |
| **K7 · Retire build-tool** | KILN-BACKLOG X0: every package native; build-tool, its selectors and the committed BUILD fronts removed | CI runs only Kiln |

K1–K3 do not wait for KILN17, and KILN17's implementation (K4) starts only
after K2. That way the plugin core is built on ports from its first line and
never needs a second refactor.

## 10. Non-claims

- **VER00 is a target policy.** Kiln can meet it before the repository's
  gate enforces it. Kiln's report will show what is live, and nothing in
  this plan calls a missing rung a pass.
- **The hermeticity levels are only as good as each host's qualification.**
  macOS and Windows have no qualified isolation today.
- **Static analysis and generated modules are defense in depth, not
  proofs.** The native sandbox layer stays `not-yet-provable` until it is
  verified.
- **Signed records move trust to a key.** A compromised trusted writer, or
  a leaked key, can sign false records. Key custody, rotation and
  revocation belong to K4's child spec.
- **No timeline is implied.** The phases are ordered; their size is
  measured as each starts.

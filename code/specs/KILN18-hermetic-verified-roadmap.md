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
   input has declared, enforced bounds (§8); and
6. **survives failure, like every other build tool here.** All 16 build
   tools must survive the same simulated failures: Kiln, the Go
   build-tool, and the Dart, C#, F#, Elixir, Haskell, Java, Kotlin, Lua,
   OCaml, Perl, Python, Ruby, Rust, Swift and TypeScript ports. They are
   held to one shared failure corpus (§8.2).

**How we get there: one package at a time, with the old engine still
flying (§9).** Nothing here is built all at once. Each step makes one more
package build the new way, adding only the pieces that package needs. The
old path keeps building everything else, and every cutover can be undone
per package.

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
6. **A ratchet, not a rewrite.** Each step lowers a measured count, such as
   direct host calls, wildcard grants, banned standard-library uses or tests
   touching the real host, and a gate stops the count rising again.
7. **Change the engine while the aircraft is flying.** Work is chosen by
   what the next package needs in order to build hermetically, never by
   building a layer completely first. A package moves to the new path only
   once it matches the old path, and it can move back with a one-line
   change.
8. **Everything Kiln depends on is swappable.** Anything outside Kiln's own
   code sits behind an interface with more than one adapter, so that it
   can be replaced without touching the core. That includes:
   - the CI system;
   - source control;
   - storage;
   - where downloads come from;
   - the sandbox;
   - toolchains; and
   - the plugin host.

   Kiln does not need to *own* a service to depend on it safely. It needs
   to name the service through an interface and check what the service
   hands back.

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
| `SourceControl` | Answer what changed, what is tracked and which revision this is (below). Its git adapter runs one pinned `git` binary, by path and digest, with schema-checked arguments |
| `WorkRoots` | Create, populate and remove private directories under one Kiln-owned root |
| `Exec` | Run declared tools inside a work root, through the sandbox port |
| `Sandbox` | The per-host isolation primitive (§4.2) |
| `Fetch` | Obtain pinned artifacts (toolchains, and later package-manager dependencies), either from what the CI system already provided or by downloading from allowlisted hosts, verify each by digest and place it in the CAS (§6.3). With the remote store adapters (§6.1), the only network access Kiln has; actions themselves get none |
| `Tools` | Unpack verified tool archives from the CAS into the tool store |
| `Stores` | The CAS, memo and ledger backends (§6) |
| `Clock` | Monotonic time for deadlines; wall time only for ledger provenance stamps |
| `Env` | Read the named variables of `Host` detection, nothing else |
| `Report` | Write the plan, results and receipts to the streams named on the command line |

**Source control is an interface, not `git`.** The core never runs `git`
or parses its output. It asks the `SourceControl` port three questions:

- `Changes(base, head)` returns a change set: each changed path, whether it
  was added, modified, deleted or renamed, and the old path of a rename;
- `Tracked(rev)` returns the files under version control, for discovery;
- `Resolve(rev)` returns an opaque revision identity, for provenance.

Adapters implement it:

- **git**, the pinned binary above, with a strict, bounded, fuzzed parser;
- **a change list**, a file that CI or another tool supplies;
- **simulated**, in `sim-host`, scripted per test.

Jujutsu, Mercurial or a snapshot diff can be added later as adapters, with
no change to the core. Every answer is validated before use: paths are
relative, normalized, free of `..` and NUL, inside the root and within a
count bound.

**A change set can only add work.** It is a hint, used to order and
explain work, never to narrow it:

- Every package's key is computed on every run, whatever the change set
  says. Whether its tests are skipped is decided by that key and the
  ledger (KILN00 §10).
- If the provider fails, times out or answers with anything malformed,
  Kiln treats every path as changed.
- A well-formed but incomplete change set is therefore harmless too: the
  omitted package is still keyed and planned.
- On trusted runs, `Tracked` and `Resolve` come only from the pinned
  version-control adapter, or from the index read through `SourceTree`.
  The change-list adapter implements `Changes` and nothing else, because
  an under-reporting `Tracked` would make packages vanish from discovery.

A wrong or missing change set therefore costs time, never correctness.

**Git's configuration is not trusted.** The repository's `.git/config` can
make `git` run arbitrary commands (`core.fsmonitor`, `core.hooksPath`,
external diff and textconv drivers, `core.sshCommand`, the pager). Legacy
actions run with the checkout writable (KILN00 §9.6), so an earlier action
could plant one. The git adapter therefore:

- runs `git` in a scrubbed environment with `GIT_CONFIG_NOSYSTEM=1`, an
  empty global configuration, `GIT_OPTIONAL_LOCKS=0` and no pager;
- passes `-c core.fsmonitor=false -c core.hooksPath=/dev/null` (`NUL` on
  Windows), `--no-ext-diff` and `--no-textconv`;
- gives `git` read-only access; and
- asks every `SourceControl` question once, at plan time, before any
  action runs. Later stages use the captured answers.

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

The baseline is a **set of sites**, not just counts. Each site is a file,
its enclosing function and the callee. A moved or renamed site counts as
new, so removing one harmless use cannot pay for adding a different one.

The counts come from `ca-capability-analyzer`, which becomes a failing step
in Kiln's own build. Lowering a baseline is an ordinary commit. Raising one
needs the reviewed exemption process of VER00 §9.2.

### 3.5 Abusable standard library: banned, removed piece by piece

Every language's standard library can reach the host without any import a
reviewer would notice (VER00 §8.6.2): Go's `print` and `println`, `os`,
`os/exec`, `net`, `syscall`, `unsafe`, `reflect`, `plugin`, `time.Now`,
`math/rand` and `fmt.Print*`; Python's `open`, `eval`, `exec`,
`__import__` and `subprocess`; Ruby's `Kernel#system`, backticks, `spawn`
and `open("|cmd")`. These are **banned**. The only exceptions are the
generated runtime layer and, during migration, the call sites recorded in
the ratchet baseline (§3.4).

A list of names is not enough in dynamic languages. A Python call such as
`getattr(__builtins__, "op" + "en")`, `importlib`, `ctypes` or
`sys.modules`, or a Ruby `send(:system, …)`, `public_send`, `method(…)`,
`instance_eval` or `const_get`, reaches a banned member without naming
it. The analyzers therefore treat these as banned or unresolved:

- dynamic dispatch on a name that is not a literal;
- reflective lookup; and
- foreign-function interfaces.

An unresolved site fails, as CLAUDE.md item 19 requires. Each evasion form
has a negative control. Until a language's analyzer has those controls,
its report says `stdlib-ban: not-live` for that language. "Banned" means
the policy; the report says how much of it is enforced.

Bans are removed piece by piece, not all at once:

1. **Denylist first.** Each language starts with a denylist of abusable
   members, enforced by its analyzer. Every existing use is recorded in
   the baseline. A new use fails the build.
2. **Retire uses in package order.** Each migration slice (§9) removes the
   banned uses on its own path and moves those services behind ports.
3. **Allowlist last.** Once a language's tools have no uses left outside
   the runtime layer, its analyzer flips to VER00's closed allowlist, and
   in-repo replacements take over the remaining standard-library roles
   (strings, JSON, regular expressions, Unicode) one at a time.

#### 3.5.1 The first piece: no `fmt` in Kiln or the build tool

`fmt` is the first standard-library package taken off the list, and it
goes further than the `fmt.Print*` entry above. Kiln
(`code/programs/go/kiln`) and the build tool
(`code/programs/go/build-tool`) MUST NOT import `fmt` in any non-test
file, `main` included (issue #21842). There are three reasons:

- **Portability.** Some hosts, such as a browser running WebAssembly or a
  small runtime, may not offer `fmt`.
- **Where text goes is the composer's choice.** Diagnostics may belong in
  a log collector, a structured store or a test, not a text stream.
- **Nothing to depend on.** A caller that can read an error's text will
  parse it (Hyrum's law). A caller that gets a value branches on the
  value.

**Scope.** The rule, and the ratchet below, cover *direct* use of `fmt`
in Kiln's and the build tool's own non-test files. They do not take
`fmt` out of the binary. It still arrives through the standard library
(`flag`, `encoding/json`, `math/big`, `runtime/debug` and others) and
through in-repo dependencies such as `grammar-tools`, `lexer` and
`parser`. Getting `fmt` out of the binary needs the dependency and
standard-library work of §3.5 above and the analyzer of §3.4. A check
that `go list -deps` of the shipped binary has no `fmt` is `not-live`
and planned as a later slice.

The pattern is the one `code/packages/go/source-control` and
`code/packages/go/source-control-git` already follow (KILN19 §5):

- **Errors are values.** Each package has a closed `Problem` enum of
  everything it can refuse. Its `*Error` carries a `Problem` and at most
  one `Index`: the position the problem applies to, such as a change or a
  line, or -1 when there is none. `Unwrap` returns the `Problem`, so
  callers use `errors.Is`. Error text comes from the package's own catalog
  and never includes outside data: no paths, revisions or tool output.
  Those come from outside and are not the package's to echo.
- **Diagnostics go to an injected `Recorder`.** The package hands
  structured `Event` values to a `Recorder` the composer supplies at the
  application boundary. `Discard` keeps nothing, and tests pass doubles.
  For composers that want text, a `RenderEvent` gives one `key=value` line
  using only `strconv`.
- **Every string has one home.**
  - `tokens.go` holds stable machine tokens: format keywords, kind words,
    problem and outcome codes, and arguments for other programs. They are
    never translated, and changing one is a format change.
  - `messages.go` holds every sentence a person reads, in a `Messages`
    catalog. `English()` returns a fresh copy. To reword a message, edit
    it there. To add a language, copy `English()` and replace its entries.
    `MessagesComplete` reports whether a catalog has a sentence for every
    problem and outcome.
- **Tests hold the line.** A package that has finished migrating keeps an
  import allowlist test that excludes `fmt`. It also fails on any
  sentence-like string literal outside `messages.go` and `tokens.go`.

`main` follows the same rule. It joins catalog sentences and `strconv`
values itself, and writes them to the stream it was given.

Each package does not need to hand-roll this shape. A shared, generated
catalog and recorder is planned as later work, possibly emitted from
Warrant `port` declarations (VER04z G4 and G5). Until it exists, a
migrating package copies the `source-control` shape.

**The ratchet.** Migration goes package by package (§9), so existing uses
are recorded in a baseline that only shrinks:

1. A test walks every non-test `.go` file under the module root. It
   parses files without build tags, so files for every build tag are
   counted, whatever the host running the test. For each package
   directory, it counts the references to `fmt`: every selector such as
   `fmt.Errorf` or `fmt.Stringer`, under whatever name the file imported
   `fmt`. A local that shadows that name is counted too: resolving shadows
   needs Go's scope rules, and a mistake there would undercount, while
   counting every selector can only overcount. A blank import counts as
   one. A dot import is refused outright, because its uses cannot be
   counted, and so is any `//go:linkname`, which can bind a local name to
   an `fmt` function without importing `fmt`.
2. It compares those counts with a checked-in baseline that lists each
   directory and its count.
3. It fails if a directory missing from the baseline uses `fmt`, or if a
   count is above its baseline. The message sends the developer to the
   package's `Messages` and `Recorder`.
4. It also fails if a count is *below* its baseline, until the same
   change lowers the baseline. A directory that reaches zero is removed
   from the baseline. So the baseline only goes down. Lowering it is an
   ordinary commit; raising it needs the reviewed exemption process of
   VER00 §9.2, as in §3.4.
5. It fails if the walk saw fewer files than a floor, or missed a known
   landmark file. A broken walk cannot pass by seeing nothing.
6. It fails on any symlink in the tree, a directory or a file. The go
   tool compiles through a symlinked directory that the walk would not
   enter, and a symlinked file can point outside the tree.
7. It fails on a file that does not parse. An unread file is not a clean
   file.

The walk includes `testdata` directories. `go vet ./...` and
`go build ./...` skip them, but Kiln compiles and runs Go programs kept
there; `testdata/declared-package-tool/main.go` is the driver of the
KILN07 Go pilot. A `testdata` exemption would also be a place to hide
new uses. Only `_test.go` files are exempt, because tests never ship.

This gate is an interim one, and it has holes:

- It is coarser than §3.4's set of sites. It counts per directory, so
  moving a use from one file to another in the same directory passes.
- It counts direct references only. A file that already uses `fmt` can
  export a wrapper, such as `func Sprintf(...)`, that `fmt`-free files
  then call. Those calls are not counted. In the same way, a function
  value, method value or type alias of an `fmt` name (`var p =
  fmt.Sprintf`, `type S = fmt.Stringer`) counts once, however often it is
  then used.

Only the call graph of the `ca-capability-analyzer` baseline (§3.4)
closes these, and it replaces this gate once that analyzer runs in
Kiln's build.
When a package reaches zero, it SHOULD gain the import allowlist test
above, which also stops `fmt` from coming back.

**Status.** The ratchet is live for `code/programs/go/kiln` and for
`code/programs/go/build-tool`, in each as `fmt_ratchet_test.go` with its
baseline in `fmt_ratchet_baseline_test.go`. Both count with the one
shared counter, `CountImportRefs` in `code/packages/go/diagnostics/guard`
(KILN20 §3.5); each program keeps its own baseline, floor, landmarks and
messages. The build tool's baseline started at 587 references in 11
directories. Its `testdata` holds no Go file today, so it has no
`testdata` landmark; the walk still covers `testdata`. Packages migrate
smallest first, and each one lowers its program's baseline in the same
change.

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
| **H3 · sealed toolchain** | Every tool is pinned and its whole closure verified by digest, whether the CI system provided it or Kiln downloaded it (§6.3); no unverified host tools; SDK closures are complete. Counts only on a host where H2 is qualified | KILN00 §11, KILN16, KILN-BACKLOG N2x; the H2 sandbox, whose root holds only the verified closure | closure completeness shown by running inside that root: a tool needing an undeclared host library (glibc, libssl) fails instead of loading it. Only then does the host fingerprint drop out of the key. Until then it stays in, and the report says `H3: not-live` |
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

`kiln.evidence/1` is a schema for one piece of assurance evidence. A plugin
supplies only:

- the **claim** it supports;
- the **verdict**: `pass`, `fail` or `not-live`; and
- for proof evidence, the digest of a certificate (DRAT, a Lean proof term,
  or a VER32 interchange object) that can be checked independently.

The core stamps the rest, and a plugin cannot set it:

- the **subject**: the digests of the inputs the producing invocation
  actually consumed. A plugin cannot name artifacts it never read.
- the **producer**: the producing step's identity (KILN17 §8.1), including
  the verifier's version.

The **rung** (E0–E6, VER00 §3) is not self-declared either. The gate policy
(§5.2) assigns it per producer and claim.

Evidence is produced by ordinary steps, and so it is keyed, memoized and
pipelined like anything else (KILN17 §8). Changing the source, the
contract, the verifier or its profile changes the subject or the tool
identity. Old evidence then simply stops matching. That is the
invalidation KILN-BACKLOG C1b asks for.

### 5.2 Hooks added to KILN17

| Hook | Type | What taps do |
|---|---|---|
| `verify` | `parallel`, cross-cutting, additive | Add evidence-producing steps to a package. Examples: Warrant-generated tests (VER04, VER04h), property runs (VER05), fuzz campaigns (VER06), bounded SAT proofs (VER19), capability audits (VER08), VER22 observed-effect scenarios. It follows `extend`'s rules (KILN17 §4.2): additive only, scope enforced by the host, no edges into existing nodes |
| `assure` | `series`, core-owned | Fold a package's evidence into its VER01 assurance report, as a `derive` step |
| `gate` | `one`, core-owned | Decide pass or fail from the assurance report. A `required` step (KILN17 §4.2) that fails closed. Its policy is an input artifact, keyed by digest and read from a protected ref (VER00 §9.2.1), so a stricter policy invalidates every earlier verdict |
| `cutoff` | `one`, **reserved and disabled** | The future certificate-based dependency cutoff (KILN-BACKLOG D0, C1a–C1c). Defined now so it needs no new slot later. The core answers "no cutoff" for every package and refuses any tap. Enabling it is a core code change with a KILN02 semantics-version bump and golden vectors, under an owner-accepted spec. It is never a flag, configuration or policy value, which would be the runtime switch VER00 §6.1 forbids |

**What the gate accepts.** The gate policy maps each required claim to the
producers allowed to make it, and to the rung each producer earns. Then:

- evidence from any other producer does not satisfy the claim, so a
  cross-cutting plugin cannot vouch for a claim it does not own;
- any `fail` for a package, from any producer, fails the gate;
- a required claim with no accepted evidence is `not-live`, which also
  fails; and
- evidence whose subject does not match the package's current inputs does
  not count.

**Tests skipped by the ledger.** `exec` products are never reused across
runs (KILN00 §7.3; KILN17 §8.3), so a test skipped by a ledger hit
produces no fresh evidence. The core bridges this explicitly. A verified,
signed ledger pass for key K (§6.2) becomes evidence with:

- as its subject, K's inputs;
- as its producer, the original step's identity (rule, step name and
  plugin identity, from K's preimage), marked `via-ledger`;
- as its claim, the claim that step declared, which the signed pass
  records; and
- the rung the policy sets.

The policy grants `via-ledger` per producer and claim, never globally. A
pass of a cross-cutting lint step therefore cannot satisfy "the tests
pass". No `exec` product is reused.

Warrant enters as plugins on these hooks:

- the Warrant compiler is a `derive` step, from `.warrant` files to
  generated tests and properties;
- running those is an `exec` step on `verify`;
- proof checkers produce `kiln.evidence/1` with certificates.

None of this touches the planner, keys, stores or scheduler.

**Observers cannot gate.** KILN17's `observe` steps never fail a run. Gates
are therefore `required` steps on `gate`, never observers, and the
assurance report is a step output, never a side effect.

### 5.3 Exporters: CI configuration from the graph

Kiln owns the graph, so it can also *describe* it for other systems. An
**exporter** is a plugin on an `export` hook (`one` per format, pure
`derive` steps). It turns the planned graph into a CI system's
configuration: GitHub Actions workflow YAML first, and later GitLab CI,
Buildkite or anything else with a schema.

- **Generated, never hand-edited.** An exported file carries a header
  naming the exporter, its identity and the graph digest it came from. A
  drift check regenerates it in CI and fails if the committed copy
  differs.
- **Kiln still decides.** The exported jobs call Kiln. They never
  re-implement selection, keys or caching in YAML, so the CI file cannot
  drift from what Kiln would run.
- **Workflows are high-privilege, so exporters are conservative.**
  - Exported YAML pins every third-party action by commit SHA.
  - It grants the least `permissions:` per job.
  - It never uses `pull_request_target`.
  - It never interpolates event fields into `run:` lines.
  - It gives no signing or store-write identity to any job but the signer
    (§6.2).
  - Permissions and action pins come from a base-branch policy, never from
    the graph.
- **Graph strings are data, never YAML.** Package paths, step names and
  arguments come from files a PR controls. An exporter emits a fixed
  template through a structured YAML encoder. Values from the graph reach
  the workflow only as data: `env:` values or a JSON matrix, each
  validated against the name grammar. They never reach `run:`, `if:`, job
  names or keys by concatenation. A name containing a newline, `${{` or a
  `:` is refused.
- **People commit it.** Kiln writes the file; a person reviews and commits
  it, under CODEOWNERS. Kiln never commits or pushes it.
- **Bounded.** Exporters are pure plugins (KILN17 §7.3), so they inherit
  the same import check, determinism vectors and bounds.

### 5.4 Other kinds of work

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
- **Memo and ledger records are claims, so they are signed, and no build
  code can sign.** Trusted jobs still run legacy fronts and third-party
  build scripts with host authority. Any of that code could ask the runner
  for the job's identity, or read a signer's memory. So:
  - build jobs only upload **unsigned deltas**;
  - one separate **signer job**, in the style of `ledger-merge`, runs no
    build code. It is the only job allowed to obtain the signing identity.
    It validates each delta strictly (KILN00 §10.2) before signing it;
  - the identity policy pins the repository, the default-branch ref, a
    `push` or `schedule` event and the signer's workflow file path. A
    `pull_request_target` run, a `workflow_dispatch` run, or any other
    ref or workflow does not match;
  - readers verify against a public identity committed on the base branch
    under CODEOWNERS. PR runs read it from the base branch.
- **What a signature covers.** Each signature is domain-separated and
  covers:
  - the record kind (memo entry, ledger pass, tombstone, quarantine), so
    one kind cannot be replayed as another;
  - the repository and store namespace, so a fork's or another
    repository's records are refused;
  - the key-schema and semantics versions; and
  - an expiry.

  An unsigned, wrongly signed, expired or foreign record is a miss.
- **Signatures alone do not stop withholding or rollback.** Anyone who can
  write the bucket, or answer for an HTTP store, can delete tombstones or
  serve an older, validly signed snapshot, and so bring back a revoked
  pass. KILN00 §10.2 fails closed for exactly this reason. Therefore:
  - the signer job also signs a **checkpoint**: a monotonic sequence
    number and the digest of the complete record set, tombstones and
    quarantines included;
  - a reader requires a checkpoint that is recent enough and at or above a
    high-water mark kept outside the store (KILN00 §10.5), and checks that
    the records it read are exactly the set the checkpoint names;
  - if any of that fails, every lookup misses; and
  - the HTTP adapter requires TLS with server authentication.

  This puts KILN00 §10.2 and VER00 §9.2.1 ("only trusted CI writes the
  cache") into the records. The store's own access control is still
  needed: it limits who can withhold or delete, which costs availability
  but never turns a miss into a pass.
- **Availability never weakens correctness.** A remote that is slow,
  failing or unreachable is a miss, within a declared timeout and retry
  budget. A run never fails because a cache was down, unless configuration
  requires the remote.
- **Bounds.** Object size, records per response, response bytes,
  concurrency and total transfer per run are all declared and enforced.
  Responses are strictly decoded.
- **Only sandboxed jobs feed the shared memo.** The signer's validation
  is structural. It cannot tell an honest memo delta from a forged one
  produced by code that ran with host authority. A build job that ran
  unsandboxed rendered fronts (build-tool-language-rules.md §8)
  therefore uploads no memo delta, only ledger deltas for its keyed
  tests.
- **Contents.** The ledger stays hashes-only. The memo and CAS hold
  artifact bytes (declarations, expansions, rendered fronts, later
  products), which may be source-derived. Each adapter therefore declares
  its confidentiality, and a public bucket requires an explicit
  configuration flag.
- **Remote execution** stays out of scope (KILN00 §3). The `Exec` port does
  not preclude it.

### 6.3 Downloads go through an interface

Kiln does not always control downloads. On GitHub Actions, `setup-go`,
`setup-python`, `actions/cache` and the runner image already fetch
toolchains and caches before Kiln starts. Other CI systems do the same in
their own ways. So the `Fetch` port has two kinds of adapter:

- **provided**, where something outside Kiln has already placed the
  artifact, such as a GitHub Actions setup step, a runner image or a
  mirror directory. Kiln locates it, verifies it against the pin, and
  imports it into the CAS. The CI system decides how the bytes arrived;
  Kiln decides whether they are the right bytes.
- **managed**, where Kiln downloads the artifact itself under the network
  rules below. This serves hosts and CI systems that provide nothing, and
  the hermetic levels that need it.

**Rules for provided artifacts.**

- **Pins never come from the provided location.** They come only from the
  tool table or lockfile, read from the base branch on trusted runs. A
  manifest or version file next to the artifact verifies nothing.
- **A provided tree has its own pin.** Setup actions give an extracted
  tree, not an archive. So a provided toolchain is pinned by a canonical
  *tree digest* over paths, modes, contents and links (recorded as links).
  This is separate from the archive digest a managed download uses.
- **Verify by copying.** Kiln hashes the tree while copying it into the
  CAS, through a held no-follow directory handle, and refuses any link
  that leaves the root.
- **Actions see only the copy.** Actions use the copy unpacked from the
  CAS into the read-only tool store (KILN00 §9.6 item 4). The provided
  path never goes on an action's `PATH` or into its environment. Setup
  trees often embed their own absolute path (a baked-in `sys.prefix`, an
  RPATH, a shebang), so a tool run from the copy could still reach back.
  Only under H2, where that path does not exist inside the root, does a
  later change to the provided tree provably not affect the run.
- **Individual pinned artifacts only.** Whole caches and installed
  dependency trees (`node_modules`, a pip cache, a module cache) are
  refused. Anything unpinned in a cache is ignored.
- **The location is configuration, not input.** On trusted runs, where to
  look comes from base-branch configuration through the `Env` port
  allowlist, never from a path a PR controls.

Swapping between adapters, or adding one for another CI system, never
changes the core. Either way, a build's outside inputs reach actions only
through `Fetch`, never through a tool reaching the network on its own:

- **Toolchains** first, as KILN00 §11 and KILN16 already pin them.
- **Package-manager dependencies** later, language by language: npm, PyPI,
  crates, Go modules, RubyGems, Hex, Hackage and the rest. Each language
  pack's scanner reads the lockfile and turns every entry into a pinned
  `fetch` step: the URL, the expected digest and a size bound. The package
  manager then runs offline against what Kiln fetched. A lockfile entry
  with no digest is a declaration error, not a network call.
- **One cache for everything.** Fetched bytes go into the CAS, so the same
  local, remote, tiered and signed stores serve source products, tool
  archives and dependencies alike. A mirror is just another store adapter.
- **For managed downloads, the network is scoped per fetch, and a PR
  cannot choose the host.**
  - A lockfile is PR-controlled. Each `fetch` step's host must therefore
    be on a per-ecosystem registry allowlist read from the base branch,
    as KILN00 §12's `lint.toml` already is.
  - Every redirect hop is checked against the same allowlist, or the
    redirect is refused.
  - DNS answers are resolved once and pinned. Private, loopback,
    link-local and metadata addresses are refused.
- **Strong pins only.** A pin must be SHA-256 or stronger. A lockfile
  entry pinned only by SHA-1 (older npm and Yarn v1) is a declaration
  error. Go's `h1:` value hashes the extracted module tree, not the
  downloaded file, so the Go scanner verifies it by re-hashing the
  extracted tree with the same algorithm before anything uses it.
- **A digest mismatch is a hard failure,** never a retry from another
  host.

This is what H2 and H3 (§4.1) need: once every outside input is a `fetch`,
the actions themselves run with no network at all.

### 6.4 Guards

Each guard has a negative control that MUST trip it.

| Guard | Fails when | Negative control |
|---|---|---|
| Signer isolation | any job other than the signer job obtains the signing identity | a build step that requests the job's identity token |
| Record domain | a record verifies under a different kind, repository or schema version | replay a signed ledger pass as a memo entry; replay a fork's record |
| Rollback | a reader accepts a record set older than its high-water mark, or one missing records the checkpoint names, or a checkpoint past its freshness window | serve an older signed snapshot; delete one tombstone; keep serving the newest checkpoint after it goes stale |
| Ledger bridge | a `via-ledger` pass satisfies a claim its original step did not make | a signed pass of an `extend` lint step offered for "the tests pass" |
| Git configuration | `git` runs a command from repository configuration | a `.git/config` that sets `core.fsmonitor` to a script that writes a file |
| Incomplete change set | a well-formed change set that omits a changed package reduces the keyed or planned set | a change list that leaves out one changed package |
| Fetch host | a fetch reaches a host off the base-branch allowlist | a lockfile URL on another host; a redirect to the metadata address; a SHA-1-only pin |
| Workflow injection | a graph string changes the exported workflow's structure | a package named with a newline or `${{` |
| Engine marker | a PR's own gate uses the PR's marker, or an invalid transition is accepted | a PR moving its own package back to legacy; promoting a package with shadow differences |
| Banned dispatch | a dynamically dispatched banned call is not flagged | `getattr(__builtins__, "op" + "en")`; `send(:system, …)` |
| Change set | a malformed or failing change set skips work | a provider that times out; one that answers `../x` |
| Fetch | an action reaches the network, or a fetched artifact is used without its digest matching | a test that opens a socket; a mirror serving altered bytes |
| Provided artifacts | a provided artifact is used unverified, in place, through an escaping link, or as a whole cache | a cache entry altered by an earlier job step; changing the provided tree after import; a link in it pointing to `/usr/lib`; a provided `node_modules` |
| Exported workflow | a committed exported file differs from a fresh export, or an export uses an unpinned action or broader `permissions:` | hand-edit an exported job; an exporter emitting `uses: x@main` |

## 7. VER00 compliance, requirement by requirement

The phase column below uses K1 to K6. Each slice in §9 delivers the part of
a phase that its packages need: K1 and K2 for the services S1 uses, K3 for
the code on S1's path, K4 in S3 and S5, K5 in S6, K6 from S2 on.

| # | Requirement (VER00) | Kiln deliverable | Phase |
|---|---|---|---|
| 1 | Closure gate (§1, §9.2) | Kiln's shipped closure is Kiln plus in-repo packages. build-tool's `golang.org/x/text` does not follow Kiln; any third-party module needs the §9.2 exemption and a hash pin | K1 |
| 2 | A lane per tool (§2.1) | Kiln consumes the Go lane (unit, property, fuzz, chaos, microbenchmarks, simulated host, Warrant backend, analyzer) and is its first full consumer | K1–K5 |
| 3 | Evidence ladder (§3) | Kiln's own report lists its E0–E5 rungs; `not-live` is never `pass` | K5 |
| 4 | Test tiers (§5) | Unit, property and fuzz tests run against `sim-host` only. A unit test that reaches the real host fails with `CapabilityViolationError`. Integration tests run in a temporary sandbox with per-scenario timeouts. The 377 and 98 host-touching tests are migrated or moved to the integration tier, by ratchet | K3 |
| 5 | Simulated host (§6.1) | `sim-host` (§3.3), compiled out and proven absent | K1 |
| 6 | Fault plans and chaos (§6.2, §6.4) | Kiln-specific plans: `ENOSPC` while writing the CAS; a torn ledger segment; a killed tool; the clock moving backwards; a source-control failure or malformed change set; a store timeout or corrupt blob; a sandbox setup failure | K3 |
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
- the git adapter's output parsers, and change lists (§3.1);
- the tsconfig, Cargo and Cabal readers in derivations;
- every remote store response.

**Go's standard library.** VER00 §8.6.2 puts no standard library above the
runtime layer. KILN17 §7.3 currently allows a short list of host-free
standard packages in pure plugins. That list is transitional: as in-repo
replacements for strings, JSON, regular expressions and Unicode pass their
own rungs, the allowlist shrinks to VER00's Go core allowlist.

## 8. Portable, tested, bounded, and surviving failure

### 8.1 Kiln on every platform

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

### 8.2 Every build tool survives the same failures

The 15 ports stay frozen at their v1 *feature* level (KILN00 §16;
build-tool-package-inputs.md §10.2). Being frozen does not excuse them from
robustness. Each one must survive failure as Kiln does, because each is
meant to become a tool other people adopt.

**One shared failure corpus.** `code/specs/fixtures/build-tool-faults/`
holds language-neutral scenarios. Each scenario gives:

- an initial simulated filesystem and repository;
- scripted processes (tools, `git`);
- a fault plan (VER00 §6.2);
- the command; and
- the required outcome.

Every port runs every scenario against its own simulated host. The faults
cover, at least:

| Area | Faults |
|---|---|
| Filesystem | a read error part-way through hashing; `ENOSPC` while writing a plan, cache or ledger; permission denied; a file that changes or disappears while it is read; a symbolic link swapped in mid-walk; a file over its size bound |
| Processes | a tool that exits nonzero, is killed, hangs past its budget, floods its output, or is missing |
| Source control | the provider failing, timing out, or answering with a malformed, oversized or out-of-root change set; the required outcome is "everything changed", never a skip |
| Time | the clock jumping backwards or forwards between steps |
| Inputs | malformed or non-UTF-8 BUILD files, change shards and manifests; cyclic dependencies; nesting deeper than the bounds allow |
| Stores | a corrupt object; a torn record; a slow or unreachable remote |

**What "survive" means.** For every scenario, a tool MUST:

1. **Fail closed.** It reports the scenario's error code and never reports
   a pass.
2. **Never corrupt state.** No partial plan, cache, ledger or output is
   visible afterwards. Writes are atomic or absent.
3. **Stay bounded.** It finishes within the scenario's declared step and
   time budget. A hang is a failure.
4. **Be repeatable.** The same scenario and seed give the same outcome.

Results are compared across ports, so a port that survives differently
from the others is a finding.

**What each port needs.** Each port needs the same pieces as Kiln, in its
own language:

- a `required_capabilities.json`;
- host services behind narrow, injected interfaces, including change
  detection behind the same `SourceControl` interface (§3.1);
- a simulated host that implements those interfaces, compiled out of its
  shipped program; and
- the denylist and ratchet of §3.5.

Each simulated host starts small, covering only the services its port
uses, and is upstreamed into that language's VER lane as the lane grows.

**Order.** Ports are taken one at a time, each in its own PR series:

1. **Go first.** Kiln and the Go `build-tool`, while the latter still runs
   CI. Their fixes land in shared Go libraries. No other language starts
   until Go's pieces (VER23b, `sim-host`, the corpus runner) are proven.
2. Then the ports whose languages already have a capability cage (Rust,
   Dart).
3. Then the rest, by how often their CI runs.

A port with no simulated host yet reports `fault-corpus: not-live`, never
`pass`.

## 9. One package at a time

### 9.1 How a package moves

Every migrated package goes through the same four states. Its state lives
in KILN-BACKLOG C0's native marker. Moving it back is a one-line change.

**A PR cannot choose its own engine.** The marker decides which engine
gates a package, so it is protected like `required.json` (KILN17 §4.2):

- it lives under CODEOWNERS;
- a PR's own gate reads it from the base branch;
- the PR check lists every state change the PR makes; and
- transitions are validated. Moving back to legacy needs the old carrier
  to still exist. Moving forward is refused while the shadow comparison
  still has unresolved differences.

1. **Legacy.** The old tool builds it. This is every package today.
2. **Shadow.** The old tool still decides. Kiln also builds the package and
   compares inputs, the dependency graph, steps and results. Any difference
   is a finding, not a failure of the build.
3. **Native.** Kiln decides; the old tool shadows it for a while.
4. **Retired.** The old tool no longer builds it, and its committed BUILD
   fronts are gone.

A package moves forward only when its comparisons are clean and its slice's
evidence (below) is green. The old engine keeps flying for every package
not yet moved.

### 9.2 Slices

Each slice is the smallest set of pieces that lets its packages reach the
native state. A slice adds:

- the ports it needs;
- the simulated-host services, fault plans and failure-corpus scenarios
  for those ports;
- the banned standard-library uses it retires (§3.5); and
- the hermeticity level it reaches, on the hosts it qualifies.

| Slice | Packages | New pieces | Done when |
|---|---|---|---|
| **S1 · one package, one host** | `go/bitset`: no in-repo dependencies; already the KILN07 pilot and the KILN-BACKLOG N3 candidate | VER23b for just the ports this path uses: `SourceTree`, `SourceControl` (git and change-list adapters), `WorkRoots`, `Exec`, `Sandbox`, `Fetch` and `Tools` (the Go SDK closure, KILN-BACKLOG N2x), `Clock`, `Report` and a directory store. `sim-host` for those services only. The first failure-corpus scenarios. The analyzer and ratchet in Kiln's build. A minimal Go language pack on KILN17's core, written to this standard from its first commit | `go/bitset` is native on Linux amd64 at H2; its failure scenarios pass; banned uses on its path are zero |
| **S2 · the same package, every host** | `go/bitset` on macOS, Windows and Linux arm64 | `Sandbox` adapters as each host qualifies; per-host scenarios | Native on each qualified host. Hosts that are not qualified stay in shadow and report H2 `not-live` |
| **S3 · dependencies** | Go packages with in-repo dependencies | Source nesting (KILN00 §7.2); memo and keys across packages (KILN17 §8) | A dependency chain is native; byte-identical cutoff is shown on it |
| **S4 · a second language** | The Haskell pilot of build-tool-language-rules.md §10 | The Haskell pack; scanners; the toolchain probe | Haskell packages are native, or rendered on the legacy path where Kiln is not yet ready |
| **S5 · shared cache** | Every native package | The memo and ledger interfaces; an S3 or HTTP adapter; signed records (§6) | A PR reuses main's signed results; an outage is a miss |
| **S6 · evidence** | Packages with Warrant specs | The `verify`, `assure` and `gate` hooks; Warrant plugins (§5) | Their assurance reports gate them |
| **S7 and on · waves** | Language by language, most templated first (build-tool-language-rules.md §10) | Whatever each wave needs, and nothing more | The language is native or retired |
| **Exporters** | Native packages' CI jobs | The `export` hook and a GitHub Actions exporter (§5.3) | The workflows for native packages are exported, reviewed and drift-checked |
| **Dependencies by fetch** | One language at a time, starting with Go modules | Lockfile scanners that emit `fetch` steps (§6.3) | That language's package manager runs offline in its actions |
| **Last · retire the old engine** | Everything | KILN-BACKLOG X0 | CI runs only Kiln |

The port work of §8.2 runs alongside the slices, one port at a time. It
does not block them.

**Ordering rules.**

- S1 is deliberately narrow. If a piece is not needed to build `go/bitset`
  hermetically on Linux, it waits.
- Every later slice may add pieces, but it never rewrites what an earlier
  slice shipped. A rewrite means the earlier slice's design was wrong, and
  that gets its own spec amendment.
- Kiln-wide goals are met as the slices accumulate, not in a separate
  phase: zero direct host calls, the full VER00 table of §7, every host
  qualified. The phases in §7's table say which slice first needs each
  row.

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

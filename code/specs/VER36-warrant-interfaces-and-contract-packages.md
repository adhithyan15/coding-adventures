# VER36 — Warrant interfaces and contract packages

| | |
|---|---|
| **Status** | r2, revised after adversarial review round 2 and the owner's decisions of 2026-12-22. Specification only; nothing here is implemented. r1 is `b3d2b24ccfb`. |
| **Layer** | Specification language and its generators: the interface face of Warrant, beside VER33's algorithm face. |
| **Builds on** | [VER04](VER04-warrant-language.md) and its family, chiefly VER04j (v1), VER04l (`v2`, `Text`), VER04m (stateful objects), VER04n (opaque types), VER04o (collections), VER04z (the Go front end; G4 `port`, G5 emitter, G6 SourceControl); [VER33](VER33-warrant-algorithm-definition-language.md); [VER29](VER29-layer-contract-linking.md); [VOS01](VOS01-component-contract-model.md), [VOS02](VOS02-interface-contracts-and-profile-linking.md); [Spec 13](13-capability-security.md); [VER00](VER00-verified-shipping-program.md) §8.6; [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4, §3.5.1; [KILN19](KILN19-source-control-port.md). |
| **Companion** | [KILN21](KILN21-interface-cutoff.md) r3: what the build does with contract digests. |
| **Amends** | Nothing by rewriting. §10 lists short dated notes. |
| **Number** | VER36: the first VER number with no file and no reference in `code/specs/` (checked at `1310aee3da8` and `3190d8bd462`). |

Every rule is marked **today** (exists; cited) or **planned**. Warrant fragments are **sketches**: no
checker has run them. Counts are from `origin/main` at `3190d8bd462`.

## 0. Decisions and the goal

### 0.1 The owner's words, 2026-12-22, verbatim

> **G.** "The idea is to make it easy knowing what the interface must look like and what the higher
> level algorithm looks like, can we generate everything that is needed to test that code both from
> a unit testing standpoint, an integration testing standpoint, fuzz testing standpoint and even SAT
> solving standpoint for example. We can leave the actual implementation a stub or let someone else
> implement the actual thing. But the moment they implement it they will have an armory of tests
> ready to go that can tell them where are they need to focus their efforts on"
>
> **O3.** "is there a way we can adopt something like our own version of Apache Thrift or something
> like that where interfaces are defined maybe in one unified language as we are trying to often
> replicate this across languages and then we use that to generate the Rust code and other language
> code and we can only have callers have access to that interface file. The other option is to
> split up the interfaces into their own packages and then only interfaces are allowed as
> dependencies. The actual implementation is not allowed to be accessed."
>
> **O4.** "We also played around with making Warrant an algorithm definition language and as part of
> that it defines interfaces as well. We can eventually retire required_capabilities.json. It mixes
> several responsibilities at the moment."
>
> **O5.** "And tests cannot depend on the real one. Only the actual application or something that is
> composing all of this can depend on the actual implementation. Everyone else gets mocks, spies,
> stubs and hostile inputs and others."
>
> **O6.** "And can we make Hyrum's law impossible here by using the spies, mocks, stubs or others
> return stuff in totally unpredictable order that anything that dependns on ordering guarantees
> might start to break?"
>
> **O7.** "I want the interface package and implementation package everywhere."
>
> **O9.** "The idea is for me to swap out the implementation of a lexer or have a JS package talk to
> a Rust lexer without having to do a lot of manual or agentic work"
>
> **O10.** "The package count in my head is an irrelevant metric. What is more important is how
> loosely or tightly coupled things are. Can I update things inside a package fearlessly without
> having to worry whether I broke something several layers up for example"

Owner answers after round 2: per-caller views **adopted**; generated code **committed with a
regeneration check**; pilots **SourceControl** (language) and **directed-graph** (cutoff).

### 0.2 The goals

1. **A package can be changed fearlessly** (O10): an edit that keeps its contract green cannot break
   anything above it. KILN21 measures this as coupling.
2. **A new implementation arrives with its full test suite already generated** (G): one Warrant
   contract yields each language's interface, every caller's doubles, every implementation's test
   armory (§5), and the bridges that let one language use another's implementation (O9).

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| V1 | Interfaces are **Warrant, extended** (VER33's decision for algorithms); no new IDL. The construct is VER04z G4's `port`. | 1, 2 |
| V2 | One lane-neutral source per contract; per-lane **contract packages** hold only committed generated code. | 2.1 |
| V3 | Effects are **declared, not modelled**: authority is a typed capability handle parameter; scopes live only in composition roots. | 2.2 |
| V4 | Every observable dimension is **decided**: promised and checked, or open and varied. | 2.5 |
| V5 | Callers depend on a generated **per-caller view** of a contract, with its own digest. | 3.3 |
| V6 | Callers test against **generated doubles** that vary open dimensions from an injected seed. Vectors run against every double, implementation and bridge. | 4 |
| V7 | Cross-language use is a generated **bridge** with declared copies. | 3.6 |
| V8 | `required_capabilities.json` is retired field by field, by ratchet, **if the owner confirms** (Q1). | 9 |
| V9 | Adoption stays partial (VER33 D2): existing code binds at rung A0 and gets the armory without being regenerated. | 5.5 |

## 1. What Warrant has and lacks

Read from the specs and `code/packages/rust/warrant-grammar/src`.

| Needed | Today | Gap |
|---|---|---|
| Types, records, variants, `Option`, `Result`, finite `error` types | VER04 §3; VER04j | none for values |
| Opaque handles; stateful protocols | VER04n; VER04m modes E and P (specified) | none in design |
| Ordered versus unordered results | `List<T>` is ordered; `Set`, `Map` are unordered, and adapters sort and run an order-independence obligation (VER04o CM1, CL3) | a `List` result whose order is not promised; a multiset is only `Map<K, Nat>` |
| An interface declaration | **None.** `op` binds an existing export (VER04 §6). VER04z G4 plans `port` in one table row | the whole construct |
| A caller-facing interface with no implementation | **None.** Warrant "produces tests, never implementations" (VER33 §3.1); `warrant-grammar/src` has `codegen.rs`, `evidence.rs`, `vectors.rs` and no interface emitter; VER04z G5 plans a Go emitter | emitters in every lane, shape rules |
| A caller's subset of an interface | None | `uses` views |
| Capabilities as parameters | VER04 §1: "capabilities need later profiles. Their syntax is rejected"; VER33 W0805 refuses `effect` and `io` | capability handle parameters |
| Borrowed, zero-copy shapes | Only binding vocabulary: VER04n OL1 `backing`, VER04s `own ... value=borrow` | a model-level `view` |
| Stable error codes | `error E = A \| B` names constructors; no numbers (VER04 §3); VER29 §9.1 has no alias or deprecation | explicit, append-only codes |
| Doubles, bridges | None | generators |
| Header | The grammar admits only `v1` (VER04j: "the second NAME must be exactly `v1`", else W0101); `profile` requires `v1` (W0801); VER04l specifies `v2` for `Text` (planned) | the `interface` profile needs `v2` and `profile` together |

## 2. Contract packages

### 2.1 Layout (planned)

- **One source.** A contract's Warrant source lives once, lane-neutral, at
  `code/specs/<name>-contract.warrant`, the location VER29 §3.1 uses (a `.warrant` "shared by every
  lane"). Header: `warrant <name>_contract v2 profile interface` (§1, last row).
- **Per-lane contract packages.** `code/packages/<lane>/<name>-contract/` holds the **committed**
  generated interface, doubles, conformance shim, test armory and literal vector files.
  Generated views live in each caller's package (§3.3). A regeneration-check job fails on any difference from the head
  generator's output, as the `*-grammar-regen-check` jobs do today. BUILD files are not committed
  (the Kiln goal).
- **No hand-written code** in a contract package. VOS02's hand-written contract crates (for example
  `vos-sched-contract/src/lib.rs` with `warrant/contract.part` and `contract.vos`) are
  grandfathered until a VOS slice generates them (§10).
- A contract package depends only on contract packages and, in test targets, on test
  infrastructure (KILN21 §2.1). Cross-contract references are by id, `contract.<pkg>.<Item>`, and
  never re-publish (VER04n OF2).
- **No `cfg`, no Cargo features** in a contract package, so it has one digest (KILN21 §3.3).

### 2.2 Operations and capability parameters (planned)

An operation's host authority is a **typed, attenuated handle** parameter, with **no path, glob or
host name**:

```text
op load_grammar(file: cap fs.read_file) -> Result<Grammar, LoadError>
```

- **Declared, not modelled.** The `interface` profile gives the effect no semantics; a claim may
  pass the handle on but not reason about what it does. Vectors for such an operation run with a
  simulated-host backend (VER00 §8.6.1, "Two backends, one interface").
- **Handles, not paths.** VER00 §8.6.4: "Handles are descriptors, not path prefixes." CLAUDE.md
  rule 17: contracts must not require native paths. The **scope** (`code/grammars/json.tokens`, one
  exact file per rule 18) appears only in the composition root's grant (§9.2), which attenuates
  before passing the handle in. The checker refuses a path, glob or host literal in a library
  contract (slice I2b).
- **Capabilities are contracts.** `fs.read_file` names a host-service contract package (planned; the
  nearest today are VER23a's generated modules and `ca-secure-io`). Its production backend is wired
  only at a root (rules 16, 17). A library holds no ambient grant (VER00 §8.6.4).
- **Authority is in the digest.** Adding or changing a capability parameter changes the view of
  every caller of that operation (§3.4). Widening a root's grant is a Spec 13 Layer 5 escalation.
- **No capability parameter means no authority** (Spec 13's default deny).

### 2.3 Borrowed shapes (planned)

`view Lexeme of source: Text` declares a span of a parameter: in the model the pair `(start, end)`
with `0 <= start <= end <= len(source)` and the observer `text(v)`. The contract also says, per
shape, whether a bridge **may copy** it (`copy at boundary: allowed`, the default) or must not
(`copy at boundary: refused`, which makes the operation unbridgeable).

| Lane | Generated form |
|---|---|
| Rust | `&'src str` inside `Token<'src>`; the method is generic over `'src` |
| Go | a substring of the input string (no copy) |
| TypeScript, Python | `{start, end}` / `(start, end)` plus a `text()` accessor over the source |

### 2.4 Error codes, append-only (planned)

```text
error SourceControlProblem
  OUT_OF_ORDER = 1
  NOT_PORTABLE = 2
```

- Each case has an explicit, unique code; a new case takes a new number; removing, renumbering or
  reusing one is a weakening (§8). Each operation lists the codes it may return.
- An error value is its code plus declared fields (an index). **No message field:** text comes from
  a message catalog the composer supplies, KILN18 §3.5.1's and KILN19's pattern (`Problem` enum,
  catalog, `errors.Is`).
- Generated forms: Rust `#[non_exhaustive]` enum; Go named integer type with constants; TypeScript
  a `number` brand with a frozen constant object, never a closed union; Python `IntEnum`. Callers
  must handle unknown codes (Rust enforces it; elsewhere a lint, planned).
- Why it matters for the lexer: `lexer::token::LexerError` has only `message`, `line` and `column`
  (`rust/lexer/src/token.rs`), and `lexer`'s own tests assert on message text
  (`src/tokenizer.rs`, `tests/indentation_progress.rs`). Round 1's citation
  (`parser/src/grammar_parser.rs`) asserts on the parser's own `GrammarParseError`, and round 2's
  `*-lexer` citation is `lisp-lexer`'s own `LexerError`; I found no clean count of callers asserting
  on `lexer::LexerError` text.

### 2.5 Every observable dimension is decided (planned)

For every result, the contract **promises** each dimension (vectors check it) or leaves it **open**
(doubles vary it, §4). The checker refuses a `List` result with neither `ordered` nor `unordered`.

| Dimension | Promise (sketch) | If open |
|---|---|---|
| Collection order | `ordered by path` / `unordered` | `Set`, `Map` always open (VER04o) |
| Which of several errors is reported first | `first error: by position` | varied |
| Determinism across calls | `deterministic` | two equal calls may differ |
| Error and diagnostic text | never promised (§2.4) | removed from the surface |
| Display text of contract types | `display` with vectors | no `Display` impl generated |
| Callback and visitor order and count | `calls visit: ordered, once per node` | varied |
| Tie order in sorts | `ties: stable` | varied |
| Identity and aliasing | `fresh` (VER04 §6) / `shared` | alternated where the lane can observe it |
| Float formatting | values compared by VER04p `same`; text never promised | removed |
| Timing and interleaving (async) | `completes: in call order` | varied in **virtual time** (§4.2) |

An open dimension is varied in **stub-scripted** outputs too: an `unordered` list a test scripts is
permuted before the caller sees it, as the real implementation is free to do.

### 2.6 Claims and vectors

Claims, examples, input contracts, `ensures` and `bound` keep their VER04 meaning. A `port` operation
may realise a `model` (VER33 §4.8), giving the oracle for properties and solver cases. Vectors are
literal files; an expected output is never computed by calling an implementation.

### 2.7 A sketch: the SourceControl pilot

KILN19's hand-written Go port (`go/source-control`, adapter `go/source-control-git`) restated:

```text
warrant source_control_contract v2 profile interface

opaque Revision sealed                       -- KILN19 §2: never parsed by the port
  ...
record Change
  path: Text
  kind: ChangeKind                           -- Added | Modified | Deleted
port ChangeProvider
  op changes(q: Query) -> Result<List<Change> ordered by path, SourceControlProblem> fresh
    first error: by position
```

`ordered by path` records KILN19's "sorts bytewise and merges duplicates" as a promise, which
vectors check. A borrowed-view fragment for the lexer, later (KILN21 §12 S5 stage 4):

```text
view Lexeme of source: Text
record Token
  kind: U32
  lexeme: Lexeme
```

## 3. Generation

### 3.1 Per-language caller interfaces (planned)

| Lane | Port | Data | Handles (VER04n) |
|---|---|---|---|
| Rust | an object-safe trait | private-field structs, constructors, accessors | private fields; VER04n OL2 sealing probe |
| Go | an interface | unexported fields, `New...`, accessors | unexported fields |
| TypeScript | `.d.ts` interface | branded readonly types with factories | branded types |
| Python | `typing.Protocol` | frozen, slotted, keyword-only dataclasses with factories | VER04n probe |

Other lanes follow the VER04i rollout order. A lane without an emitter gives that lane's callers no
cutoff.

### 3.2 Shape rules (planned)

| Rule | Why (round 1, C2) |
|---|---|
| No public fields; constructors and accessors only; an added field has a default and is set through a builder | Struct literals, exhaustive destructuring, Go unkeyed literals, keyword construction |
| Non-exhaustive error codes (§2.4) | Exhaustive matches |
| Per-lane **forbidden names**: `then`, `toJSON`, `constructor`, `valueOf`, `toString`; Go `String`, `Error`, `Format`, `GoString`, `MarshalJSON`, `UnmarshalJSON`; Python dunders; Rust `std` prelude trait method names | They change language protocols |
| No `Deref`, no inherent methods beyond accessors, no blanket impls except generated view impls | Shadowing, E0034, inference |
| Derives, standard-trait impls and auto traits (`Send`, `Sync`) declared and statically asserted | Inference, E0119, auto-trait leaks |
| No `impl Trait` or bare `async fn` in generated signatures | Auto traits leak through opaque returns |
| No `export *`; no glob re-exports; a lint against callers' glob imports (planned) | Silent drops (TypeScript), collisions (Rust) |
| Attributes (`#[deprecated]`, `#[must_use]`) only from the contract | `clippy -D warnings` |
| Go comparability declared; no locks in generated types | Comparability, `copylocks` |

### 3.3 Per-caller views (planned; owner decision)

A caller declares what it uses, in its own lane-neutral Warrant file (`code/specs/<caller>.warrant`,
VER29's location):

```text
uses contract.source-control-contract: ChangeProvider.changes, Change.path, Change.kind, SourceControlProblem
```

- **Generated per lane, committed in the caller's package:** a Rust view trait with a blanket impl
  over the full trait, forwarding by UFCS (`<T as ChangeProvider>::changes`), so the caller's code
  names only view items and a new item of the full trait cannot collide; a Go interface declared in
  the caller's package (the Go idiom); a TypeScript `Pick<...>`; a Python Protocol.
- **Enforcement:** the caller is bounded by its view trait or interface; a lint forbids naming the
  full contract type outside the generated view module (planned).
- **Digest `V(C, K)`:** the canonical text of the named items, their transitive type closure, the
  error codes each named operation may return, its promised dimensions, and every claim and vector
  that mentions only named items (KILN21 §3.1).
- **No view** means the whole contract (`V = I`), the default during migration.

### 3.4 What each addition reaches, and what remains (round 1, C2 and M3)

With views and §3.2, "reaches" means the change alters a digest the package is verified on.

| Change to contract `K` | Implementations, bridges, roots (`I`) | Callers |
|---|---|---|
| A new operation, type or field (with default) | yes | **none**: no existing view names it |
| A new error code an operation may return | yes | callers whose view names that operation |
| A new derive, standard-trait impl or attribute on a viewed item | yes | callers whose view names the item (inference, lints) |
| A capability parameter, or any signature change, of a viewed operation | yes | callers whose view names it |
| A new or changed promise, claim or vector about viewed items only | yes | callers whose view names them |
| Anything about items no view names | yes | none |

Additions are caller-invisible **only because** of private fields with builders, non-exhaustive
codes, UFCS view forwarding, no glob re-exports and the forbidden names; each rule needs a negative
control before cutoff relies on it (slice I4b). What remains of the surface: Rust layout
(`size_of`, alignment, niches) of generated types is observable and declared not promised, with no
check; `unsafe`, transmutes and reflection read past any surface (VER29 §8's reach pass, planned);
Python `mock.patch("pkg.module")` strings can name an implementation module (lint, planned).

### 3.5 Every package gets a contract, cheaply (owner decision O7)

There is no "fully specified" exemption. A pure function such as `sha256` (183 direct Cargo
dependents) gets a **monomorphic** contract: no type parameters of its own, and an object-safe
trait. Most callers take `&dyn Sha256` (one extra parameter, no type parameter spreading upward);
only a hot path that wants static dispatch takes `<H: Sha256>`. The root passes the
implementation. The cost is a parameter on every call chain that reaches the function; Q2 keeps it
open. Link-time selection (one generated "selected implementation" crate) is **not** recommended: it
puts the implementation back in every caller's compile.

### 3.6 Bridges (planned; O9)

A bridge is a generated **implementation** of a contract in lane A backed by an implementation in
lane B, over a declared transport (`wasm` or native FFI). Generated from the same source, per
(contract, A, B, transport). Rules:

- It passes the same vectors as a native implementation, in lane A's runner.
- Every copy of a borrowed shape at the boundary is listed in its generated metadata; a shape with
  `copy at boundary: refused` cannot be bridged (§2.3).
- The foreign artefact (a wasm module, a native library) is built by an **assembly** that wires the
  lane-B implementation (KILN21 §2.1); the bridge is wired by a lane-A root. Swapping native for
  bridged is one line at that root.
- Today's hand-written wrappers (45 wasm and 29 Mosaic packages were in #21934's Windows build)
  become generated bridges under the KILN21 ratchet.

## 4. Doubles and variation

### 4.1 The doubles (planned)

Generated in every lane, in the contract package, depended on only by test targets:

| Double | Behaviour |
|---|---|
| **Stub** | Two script forms. `assume(input).returns(output)`: hypothetical, to reach a caller's path the real implementation might not take; **not replayed**. `expect_real(input).returns(output)`: a claim about the real implementation; **replayed** against head (§6). Every scripted output is checked against the contract when scripted; an illegal one fails. Open dimensions of scripted outputs are varied (§2.5). |
| **Spy** | Records calls (inputs, order, count). |
| **Mock** | A stub plus expectations on calls. |
| **Hostile** | Unscripted, contract-legal adversarial results: boundary values, every code the operation may return, every open dimension varied; where the operation realises a `model`, results from the model. |
| **Conformance shim** | Wraps a real implementation at roots (§4.4). |

Protocol contracts (VER04m mode P) generate doubles that refuse out-of-protocol calls.

### 4.2 The variation schedule (planned)

A test that uses doubles runs once per **schedule**; a schedule fixes how every open dimension of
every call is varied. A test with several doubles uses **zipped** schedules (schedule *i* of every
double together), not their product.

1. **Deterministic adversarial schedules, always run:** reversed; rotated by one; sorted by the
   wrong key; empty and singleton results where legal; every declared error code once.
2. **`K` random schedules.** `K = 3` in pull requests, `K = 32` in scheduled and `ci-full-build`
   runs. `K` has a floor of 1; the deterministic schedules are never dropped.
3. **Time is virtual.** Timing and interleaving are varied through an injected clock or scheduler,
   never by sleeping.
4. **Budget:** repeats may add at most the smaller of 120 s and one baseline run of the package's
   tests, and at most 20 CPU-minutes per pull request in aggregate. A package over budget lowers `K`
   only through reviewed metadata; every reduction is a ratchet site (KILN18 §3.4).

### 4.3 Seeds (planned)

- **Injected**, never ambient (CLAUDE.md rule 17): the seed is a constructor parameter of the
  double; the generated test harness, the test program's root, passes it in.
- **A weekly epoch.** Pull-request seeds are `H(contract digest, test name, epoch)`; the epoch is a
  committed value that a scheduled commit on `main` advances weekly. A pull request uses its base's
  epoch, so its result is reproducible, and callers cannot overfit to fixed seeds for long.
- Every failure prints the seed, the dimension and its value, and a one-line replay command.

### 4.4 The conformance shim at roots (planned)

Roots and test assemblies wire `Conforming<Impl>` in their integration tests. Per call it checks the
real result against the contract (types, `ensures`, promises, legal codes), re-scrambles every open
dimension, and in full builds records the call for §6. The shim never appears in a shipped artefact
(a lint in the style of VOS02 SH16, planned).

### 4.5 Doubles and bridges stay honest (planned)

- Vectors and claims run against **every double and bridge**, as against every implementation. A
  double that varies a promised dimension, or returns an illegal value, fails its contract's build.
  Sabotaged doubles (a broken promised order, an undeclared code) are negative controls.
- **Output-space coverage** (round 2, H-1): outputs recorded at roots and in the implementation's
  suite are classified by shape (length class, error code, empty, singleton, boundary values). Every
  class must be producible by the hostile double's generator. A class it cannot produce is a finding
  in the focus report and blocks cutoff eligibility (KILN21 §5.1).

### 4.6 What this does not make impossible

The claim (Q4): **reliance on a declared-open dimension fails in the caller's own pull request**.

| Route left open | Layer | Status |
|---|---|---|
| Reliance no test observes | consumer vectors (§6), mutation gate (§7), full builds (KILN21 §8) | partly; otherwise a gap |
| A legal output no double produced | output-space coverage (§4.5) | planned; classes outside the classifier are a gap |
| Performance, memory, complexity | `bound` claims (VER20) where declared; budgets (VER07) | gap unless declared |
| Panics and aborts | only when modelled (`rejects`; VER33 §4.8 `panic_messages`) | undeclared panics: gap |
| Dimensions nobody enumerated | variation by **type**: every collection not `ordered`, every `Set`/`Map`, every value not declared stable | outside the type system (allocation identity): gap |
| Rust `Debug` text | a lint against comparing `{:?}` output to literals | planned; gap |
| Logs, files, environment | capability-gated: output only through injected capabilities whose doubles vary; Spec 13 Layer 4 and VER08a, VER08b, VER08c look for escapes | partly |
| Reflection, `unsafe` | VER29 §8 | planned |

### 4.7 Flakiness policy

A seed-dependent failure is a real reliance bug: never retried, quarantined or skipped. Pull-request
seeds are fixed per epoch. A failure under a fresh seed (full build or a new epoch) files a
`reliance-bug` issue against the caller, is **not** a cutoff escape (KILN21 §8.2), and does not block
unrelated pull requests: the epoch-advance commit records each such (caller, seed) in the caller's
committed known-reliance list, a ratchet that may only shrink.

## 5. Implementations and the test armory

### 5.1 Binding and realization

An implementation binds the contract's ports with today's binding vocabulary (VER04 §6, VER04d;
rung A0 of VER33) and may declare `realizes` (VER33 §4.8). Its kind is VOS02's `production`,
`reference` or `any`; a `reference` implementation is not a test double outside roots and test
assemblies.

### 5.2 The generated stub (planned)

`contract new-impl <contract> <lane>` generates an implementation whose every body returns a typed
`Unimplemented` error (a reserved code). The whole armory compiles and runs on day one, and fails.

### 5.3 The armory

| Kind | Generated from | Runs in | Status |
|---|---|---|---|
| Unit tests, portable vectors | claims, examples, vector files | the implementation's suite, every lane | today for bound `op`s (VER04h, VER04i; `warrant-grammar` `evidence.rs`, `vectors.rs`); planned for ports |
| Property tests | claims | suite | today: VER04h (supersedes VER04f's helper), VER05 engines |
| Coverage-guided fuzzing, hostile inputs | input contracts | suite, full builds | today: VER06 and bindings, VER04h fuzz suites |
| Exhaustive tests | claims over small domains | suite | today bounded-exhaustive (VER04h); `domain: full` planned (LV-007d) |
| Solver cases, bounded checks | claims, input contracts | suite; `bounded(k)` only with WIR | planned: VER34 (A1) |
| Kernel proofs | the model (A2), lifted code (A3) | proof jobs | planned: VER33 §5, §8 |
| Integration tests | the conformance shim | roots, test assemblies | planned: §4.4, §5.6 |
| Mutation gate | the implementation | its verify set | planned: §7 |
| Doubles for callers; bridges | the contract | callers' tests; lane-A roots | planned: §4, §3.6 |
| Consumer vectors | `expect_real` stubs, root recordings | the implementation's suite | planned: §6 |

### 5.4 The focus report (planned)

One per implementation and lane: JSON (`contract-focus/1`) for agents and a short human summary,
**failures first, grouped by operation**, then unproven, then passing. Per claim and operation:
status (pass, fail, unproven, with the rung, VER33 §1.5); which kinds of test failed; the smallest
failing vector or counterexample, from solver or fuzz shrinking, with replay; coverage holes;
surviving mutants; output-space classes the hostile double cannot produce; callers with only
`assume` scripts (a count).

### 5.5 Partial adoption

Nobody must adopt generated interfaces, generated implementations or proofs (VER33 D2). Existing
code binds through A0 and gets every row of §5.3 that exists for `op`s today, without being
regenerated. Contracts are what cutoff needs, not what testing needs.

### 5.6 Test assemblies and grammar vectors (round 2, H-3)

End-to-end tests ("this Python text parses to this AST") run only in **test assemblies**: roots with
no dependents that wire the real implementations (KILN21 §2.1). The front ends' tests become data:
each vector carries the `.tokens`/`.grammar` source and a contract-level serialised grammar
(defined by `grammar-tools-contract`), never generated Rust. They run in a test assembly wiring the
lexer, parser and grammar-tools implementations, which is in the `verify_set` of each.

Today 102 files under `code/packages/rust` end in `_grammar.rs`, one of them named
`_lexer_grammar.rs`; by my classification 49 define `token_grammar()`, 43 `parser_grammar()`, and 10
neither (the review counted 52, 46 and 4). `grammar-tools compile-tokens` emits them as struct
literals of `grammar_tools` types; stage 3 of the lexer (KILN21 §12) changes that template to emit
constructor calls against `grammar-tools-contract` and regenerates all of them.

## 6. Consumer-recorded vectors (planned)

Vectors live **in the consumer's package**, are owned by it, are registered with the target
contract, are counted in the target's `S(K)` and not its `I(K)`, and replay against head
implementations in their `verify_set` (KILN21 §3.1, §4.1).

| Source | Recorded | Replayed as |
|---|---|---|
| `expect_real` stub scripts | every caller test run | `input → output`, compared modulo open dimensions; never shrunk (a scripted output belongs to its input) |
| Spies | inputs callers pass | inputs; the result is checked against the contract's predicates |
| Root and test-assembly runs, via the shim | full builds | `input → real output`, modulo open dimensions |

`assume` scripts are not recorded. A cap of 1,000 vectors per (consumer, contract) **fails** when
exceeded, never truncates; it is raised by reviewed metadata. A drift check fails when recorded
vectors differ from the committed ones.

**Why this holds when callers see only doubles.** Three directions of drift: a double promising more
than the real implementation (caught by §4.5's vectors against doubles); a caller's `expect_real`
claim the implementation does not meet (caught by replay); a legal real output no double ever
produced (caught by output-space coverage, §4.5). What remains is behaviour no script, vector or root
exercises; §7 measures it.

## 7. The mutation gate (planned)

Mutants of the implementation that compile are generated (`cargo-mutants` for Rust, unused in the
repository today; other lanes per slice). The gate counts mutants killed by the **contract suite
alone** (vectors, consumer vectors, properties, and fuzzing at a deterministic budget and seed).
Eligibility for cutoff: at least **95% of viable, non-equivalent mutants** killed overall and at
least **80% per operation**; equivalent mutants are listed with a reason, reviewed, and capped at 5%.
Survivors appear in the focus report. Precedent: VER04n §11's sabotage controls, TF01's sabotage
runner.

## 8. Contract-change governance (planned)

| Change | Requirement |
|---|---|
| Adding a vector, claim or promise | ordinary review |
| **Any edit or deletion of an existing vector**, a promise weakened (`ordered` to `unordered`), a `rejects` widened, an error code removed or renumbered | a weakening: VER29 §5.3.1's `contract_regression_gate` fails unless a commit carries `Contract-Change-Accepted: <contract id>: <reason>`; KILN21 §8.3's revocation clock applies |
| A consumer's recorded vectors | only the consumer may change them; such a pull request may not also touch the target's implementation or contract |
| Unattributable change | every item counts as changed |
| Widening a root's grant | Spec 13 Layer 5 approval, as today |

Code-owner review of vector directories and role metadata needs CODEOWNERS lines; the repository has
one owner and no per-package ownership (Q3).

## 9. Retiring `required_capabilities.json` (if the owner confirms, Q1)

### 9.1 What the files hold

Files named exactly `required_capabilities.json`: **4,395** (4,311 under `code/packages`, 75
`code/programs`, 8 `code/specs`, 1 `code/tests`), plus 4 scaffold fixtures named
`*_required_capabilities.json` (4,399 with the suffix). Counted by a JSON reader over every blob:

| Responsibility | Fields | Count |
|---|---|---|
| Host-authority grants | 1,327 `capabilities` objects (`category`, `action`, `target`, `justification`) and 325 string entries | 681 files grant anything |
| No authority | empty lists, bare empty lists, or only `false` flags | 3,714 files |
| Toolchain and dependency facts | `dependencies`, `local_dependencies`, `min_version`, `test_framework`, `grammar_tools`, `requires`, `language(s)`, `tools`, `runtime`, `optional` | about 30 files |
| Lint exceptions | `banned_construct_exceptions` | 8 files |
| Schema drift | 158 bare lists; 41 `required_capabilities`, 6 `abilities`, 1 `permissions` keys; 2 files (`csharp/sql-planner`, `fsharp/sql-planner`) with only `"network": false`, `"filesystem": false`, `"subprocess": false` | 208 files |

### 9.2 Where each responsibility goes

| Responsibility | Destination |
|---|---|
| A library's authority | capability handle parameters (§2.2) |
| An application's or assembly's authority, with scopes | the root's grant list: what it acquires and which contract it hands each attenuated handle to (a Warrant `assembly` declaration, planned; VOS02 profiles keep their manifest) |
| Role, toolchain and dependency facts | package metadata reusing VOS02's `vos.toml` schema (`kind`, `contract`), extended with the KILN21 §2.1 roles |
| Lint exceptions | the analyzer's configuration, signed under Spec 13 Layer 3 |

During migration, `ca-capability-analyzer`, `capability-cage-generator`,
`required-capabilities-compiler`, VER23a's modules and Spec 13 Layer 4 read a **generated** JSON
from the new sources, and VER04z G5's cross-check compares it with the committed file until that
file is deleted.

### 9.3 The ratchet

A committed baseline of sites counts files, grant entries, non-authority fields and drift shapes;
each only falls. Order: (R2) normalise drift; (R3) delete files that grant nothing (**owner
decision**, Q1); (R4) move toolchain fields and exceptions; (R6) move grants contract by contract.

## 10. Notes for other specifications (2026-12-22)

| Spec | Note |
|---|---|
| VER33 | §4.5 unchanged for the algorithm profile. The `interface` profile admits declared capability handles, `port`, `view` and `uses` (VER36 §2, §3). |
| VER29 | §3.1's lane-neutral `code/specs/<package>.warrant` is the home of contract sources and `uses` views; per-lane contract packages map to it in the build tool. §5.3.1's trailer gate governs vector weakening. KILN21 r3 replaces §11's "full rebuilds follow the Cargo graph" for contract-backed packages. |
| VOS02 | Its vocabulary is adopted repository-wide and its `vos.toml` schema is reused for roles. Its hand-written contract crates are grandfathered until generated. `reference` as "an executable oracle for monitors and tests" is confined to roots and test assemblies. |
| VOS01 | SH15's ban on `include!`, `#[path]` and `build.rs` is generalised repository-wide as KILN21 §2.2 rule 4, for cross-package reads. |
| Spec 13 | If Q1 is confirmed, Layer 1's manifest is retired by ratchet, reversing the backfill of explicit empty manifests as "metadata hardening". Default deny, Layer 3 exceptions and Layer 5 approvals stay. |
| VER04 | §1's "capabilities need later profiles" is answered by the `interface` profile. |
| VER04z | G4 is specified here; G5 generalises to every lane; G6 is the pilot. §1's "`required_capabilities.json` stays as the grant manifest" (2026-12-17) is reversed only if Q1 is confirmed. |
| CLAUDE.md | Rules 17 and 19 name `required_capabilities.json`; if Q1 is confirmed they need the owner's amendment (slice R0). |

## 11. Slices

About 100 to 400 lines each, with tests and negative controls. **OR** marks owner review
(CODEOWNERS-protected paths or policy).

| # | Slice | Depends on | OR |
|---|---|---|---|
| I1a | Grammar: `v2` with `profile interface`; `port`; corpus cases (VER04c rules) | — | yes |
| I1b | Grammar: `view`, numbered `error` cases, `ordered`/`unordered` | I1a | yes |
| I1c | Grammar: `cap` parameters, `uses` | I1a | yes |
| I2a | Checker: the dimension rule (§2.5), forbidden names | I1b | |
| I2b | Checker: append-only codes against base; no path, glob or host literal in a library contract | I1b, I1c | |
| I3 | Go front end accepts the same fixtures (VER04z G4) | I1c | |
| I4a | Go emitter for ports and data (VER04z G5) | I2a | |
| I4b | Go shape-rule negative controls | I4a | |
| I5 | Go doubles: stub (`assume`/`expect_real`), spy, mock | I4a | |
| I6 | Go hostile double, schedules, virtual time, seed epoch | I5 | |
| I7 | Vectors against doubles; sabotaged-double controls; output-space classifier | I6 | |
| I8 | **SourceControl pilot** (VER04z G6): contract, generated port replaces `go/source-control`'s hand-written one | I4a, I7 | yes |
| I9 | Views: Go generation and `V` digest | I1c, I4a | |
| I10 | Conformance shim and recording | I6 | |
| I11 | `new-impl` stub generator; focus report | I7 | |
| I12 | Consumer vectors: record, store, replay, drift check | I5, I10 | |
| I13a | Rust emitter: traits, data, constructors | I2a | |
| I13b | Rust shape rules, static assertions and controls | I13a | |
| I13c | Rust views (UFCS blanket impls) and doubles | I13a, I9 | |
| I14 | directed-graph contracts (with `graph`), Rust, Go, Python, TypeScript (cutoff pilot, KILN21 S3) | I13c | yes |
| I15 | Mutation gate for Rust | I11 | |
| I16 | TypeScript emitter and doubles | I7 | |
| I17 | Python emitter and doubles | I7 | |
| I18 | Bridge generator: TypeScript over wasm to Rust, first contract | I13c, I16 | |
| I19 | Governance: trailer gate over vectors; consumer-vector isolation rule | I2b | yes |
| R0 | CLAUDE.md rules 17 and 19 amendment, if Q1 is confirmed | Q1 | yes |
| R1 | Survey tool and ratchet baseline | — | |
| R2 | Normalise drift shapes | R1 | |
| R3 | Delete zero-authority files (if Q1) | R2, Q1 | yes |
| R4 | Move toolchain fields and exceptions | R2 | |
| R5 | Capability contracts (`fs.read_file` first); generated compatibility JSON | I13a | |
| R6 | Grants move into contracts and root grant lists | R5 | yes |

## 12. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | Retire `required_capabilities.json`? It reverses VER04z §1 (2026-12-17), needs CLAUDE.md rules 17 and 19 amended, and deletes 3,714 manifests that grant nothing, against Spec 13's backfill rationale. | Yes, by ratchet; deletion (R3) only after the analyzer treats absence as empty. |
| Q2 | No exemption besides test infrastructure: is a parameter on every call chain to a pure function (§3.5) acceptable? | Yes; measure in I14 and revisit. |
| Q3 | CODEOWNERS for `ci.yml`, the build tool, vector and consumer-vector directories, and role metadata? | `ci.yml`, build tool and roles yes; vectors through the trailer gate. |
| Q4 | Claim wording: "reliance on open behaviour is made visible", not "impossible". | Accept. |
| Q5 | Parameters: `K` = 3 / 32 with a weekly epoch; budget min(120 s, one baseline run) and 20 CPU-minutes per pull request; 95% / 80% mutation kill; 1,000 consumer vectors. | Accept (the round-2 review's recommendations). |

## 13. Non-claims

- Variation makes reliance on open behaviour visible; it does not make Hyrum's law impossible (§4.6).
- Doubles and bridges are only as honest as the contract and its vectors (§4.5).
- A green armory is `tested` (VER31 rung 1) unless a lifter raises it (VER33 §1).
- Counts are from one revision; the ratchets recount.

## 14. Review response

| Round | Finding | Where |
|---|---|---|
| 1 | C1 | §4.5, §6, §7 |
| 1 | C2 | §3.2 to §3.4 |
| 1 | H6 | §8 |
| 1 | M2 | §4 |
| 1 | M3 | §3.4 |
| 2 | H-1 | §4.5, §4.6, §6 |
| 2 | H-2 | §4.1, §6 |
| 2 | H-3 | §5.6 |
| 2 | H-6 | §2.1 |
| 2 | H-9 | §2.2 |
| 2 | H-11 | §8 |
| 2 | M-2 | §6 |
| 2 | M-5 | §2.1, §10, §11 (R0), Q1 |
| 2 | M-8 | §4.2, §4.3, §4.7 |
| 2 | M-9 | §3.5, Q2 |
| 2 | M-10 | §11 |
| 2 | L-2 | §5.6 |
| 2 | L-3 | §2.4 |
| 2 | L-4 | §9.1 |
| 2 | L-5 | §1, §2.1, §2.7 |
| 2 | L-6 | §4.6 |
| 2 | L-7 | §2.5 |

The other findings are KILN21's; its §14 maps them.

## 15. Change record

- **r1** (`b3d2b24ccfb`): contract packages, the `interface` profile, doubles and variation, the
  armory, consumer vectors, the mutation gate, the retirement plan.
- **r2** (this revision): fearless change as the first goal; per-caller `uses` views; bridges;
  capability handles without paths; one lane-neutral source; committed generated code; `assume` and
  `expect_real`; output-space coverage; zipped schedules, virtual time, a weekly seed epoch;
  monomorphic contracts; test assemblies and grammar vectors as data; VER29's trailer gate for
  governance; corrected counts; SourceControl and directed-graph pilots; split slices.

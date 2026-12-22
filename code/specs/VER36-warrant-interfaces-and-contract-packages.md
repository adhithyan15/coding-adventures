# VER36 — Warrant interfaces and contract packages

| | |
|---|---|
| **Status** | Draft for owner approval, 2026-12-22. Specification only; nothing here is implemented. |
| **Layer** | Specification language and its generators: the interface face of Warrant, beside VER33's algorithm face. |
| **Builds on** | [VER04](VER04-warrant-language.md) and the VER04a to VER04z family, chiefly VER04m (stateful objects), VER04n (opaque types), VER04o (collections), VER04z (the Go front end and its planned `port` declarations, G4 and G5); [VER33](VER33-warrant-algorithm-definition-language.md) (the adoption ladder, §4.8 realization); [VER29](VER29-layer-contract-linking.md); [VOS02](VOS02-interface-contracts-and-profile-linking.md); [Spec 13](13-capability-security.md); [VER00](VER00-verified-shipping-program.md) §8.6; [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4 and §3.5.1. |
| **Companion** | [KILN21](KILN21-interface-cutoff.md) r2: what the build does with contract digests. |
| **Amends** | Nothing by rewriting. §10 lists short dated notes for VER33, VER29, VOS02, Spec 13, VER04 and VER04z. |
| **Number** | VER36 is the first unused VER number: `code/specs/` at `1310aee3da8` has VER00 to VER35 (with gaps) and no file or reference naming VER36. |

Every rule is marked **today** (exists; cited) or **planned**. A planned check is never reported as
a pass. Warrant fragments are **sketches**: no checker has run them.

## 0. Decisions and the goal

### 0.1 The owner's words, 2026-12-22, verbatim

> **G (the goal).** "The idea is to make it easy knowing what the interface must look like and what
> the higher level algorithm looks like, can we generate everything that is needed to test that
> code both from a unit testing standpoint, an integration testing standpoint, fuzz testing
> standpoint and even SAT solving standpoint for example. We can leave the actual implementation a
> stub or let someone else implement the actual thing. But the moment they implement it they will
> have an armory of tests ready to go that can tell them where are they need to focus their
> efforts on"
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

### 0.2 The headline goal

**A new implementation arrives with its full test suite already generated.** One Warrant contract
yields the caller-facing interface in each language, the doubles every caller tests against, and
the armory every implementation is judged by (§5): unit vectors, properties, fuzzing, exhaustive
runs, solver-chosen cases, proofs where a lifter exists, integration checks, a mutation gate, and a
focus report that says where to work next. The implementation may start as a generated stub.

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| V1 | Interfaces are **Warrant, extended**, as VER33 decided for algorithms; no new IDL. The construct is VER04z G4's `port`, specified here for every lane. | 1, 2 |
| V2 | A **contract package** holds the Warrant source and everything generated from it; it holds no implementation. | 2.1 |
| V3 | Effects are **declared, not modelled**: host authority is a capability parameter of an operation, in a new `interface` profile. VER33 §4.5 keeps them out of the algorithm profile, and still does. | 2.2 |
| V4 | Every observable dimension of every result is **decided** by the contract: promised, or open and varied. Nothing is "unspecified but stable". | 2.5 |
| V5 | Generated shapes make most additions invisible to callers (§3.2); KILN21 still verifies direct callers on every digest change until those rules are live. | 3 |
| V6 | Callers test against **generated doubles** that vary every open dimension from an injected seed (O5, O6). The contract vectors run against every double and every implementation. | 4 |
| V7 | `required_capabilities.json` is retired **field by field, by ratchet**, never by flag day. | 9 |
| V8 | Adoption stays partial (VER33 D2): existing code binds at rung A0 and gets the armory without being regenerated. | 5.5 |

## 1. What Warrant has and lacks

Read from the specs and `code/packages/rust/warrant-grammar/src` at `1310aee3da8`.

| Needed | Today | Gap |
|---|---|---|
| Types, records, variants, `Option`, `Result`, finite `error` types | VER04 §3; VER04j | none for values |
| Opaque handles with makers and observers | VER04n (specified; slices O1 to O4 planned) | none in design |
| Stateful protocols | VER04m modes E and P (specified) | none in design |
| Ordered versus unordered collections | `List<T>` is ordered; `Set<K>`, `Map<K,V>` have no order and the adapter sorts and runs an order-independence obligation (VER04o CM1, CL3) | No way to say a *list* result's order is not promised; no multiset except `Map<K, Nat>` (VER04o) |
| An interface declaration | **None.** `op` binds an existing export (VER04 §6); VER04z G4 plans `port` ("operations, errors, bounds, and the capability each operation needs") | The whole construct; VER04z G4 is one line in a slice table |
| Generating a caller interface with no implementation | **None.** Warrant "produces tests, never implementations" (VER33 §3.1); VER33 A4 generates implementations; `warrant-grammar/src` has `codegen.rs`, `evidence.rs`, `vectors.rs` and no interface emitter. VER04z G5 plans a Go interface emitter | Emitters for every lane, with shape rules |
| Effects and capabilities as parameters | VER04 §1: "capabilities need later profiles. Their syntax is rejected, never ignored." VER33 W0805 refuses `effect` and `io` in the algorithm profile. VER00 §4.3 sketches `requires fs.write` on a scenario, unimplemented | Capability parameters, declared and not modelled |
| Borrowed, zero-copy shapes | Only as **binding** vocabulary for adapters: VER04n OL1 `backing`, VER04s `own ... value=borrow`, VER04m's `'a`-borrowing cursors. The model is value-semantic | A model-level view type that generates borrowed shapes |
| Stable, append-only error codes | `error E = A \| B` names constructors (VER04 §3); no numbers, no append rule. VER29 §9.1: no alias or deprecation | Explicit codes and an append-only rule |
| Generated doubles | None | Stub, spy, mock, hostile double, conformance shim |
| Portable vectors and lane runners | VER04e (TFV), VER04i (corpus, eighteen lanes), VER04r | Vectors for ports (calls on handles), consumer-owned vectors |

## 2. Contract packages

### 2.1 Layout (planned)

A contract package is named `<thing>-contract` in each language directory that publishes it, and
its source of truth is one file, `contract.warrant`, in the package. The header selects a new
profile: `warrant lexer_contract v2 profile interface` (the `profile` word exists, VER33 §4.9).

| Held in the package | Committed? |
|---|---|
| `contract.warrant`; literal vector files (`vectors/*.tfv`); consumer vectors registered by others (§6) | yes |
| Generated per-language interface, doubles, conformance shim, test armory | no: generated at build time (KILN21 Q1), hashed into the digest |

Rules. A contract package depends only on other contract packages. It contains no hand-written code
in any lane; a lane that needs glue gets it from the generator. A `port` declares operations on a
receiver; `record`, `variant`, `error`, `opaque` (VER04n) and stateful protocols (VER04m) declare
data and handles. Cross-contract references are by contract id, `contract.<pkg>.<Item>`, extending
VER29 §3.1's shapes; a reference never re-publishes the item (VER04n OF2).

### 2.2 Operations and capability parameters (planned)

An operation's host authority is a **capability parameter**, typed by a capability contract:

```text
op load(fs: cap fs.read("code/grammars/*.tokens"), name: Text) -> Result<Grammar, LoadError>
```

- **Declared, not modelled.** The `interface` profile gives the effect no semantics. A claim may
  pass a capability on but may not reason about what it does. Vectors for such an operation run
  with a simulated-host backend (VER00 §8.6.1, "Two backends, one interface").
- **Capabilities are contracts.** `fs.read` names a host-service contract package (planned; today
  the nearest things are VER23a's generated modules and `ca-secure-io`). Its production backend is
  wired only at a composition root (CLAUDE.md rules 16 and 17). A library holds no ambient grant
  (VER00 §8.6.4).
- **The scope is part of the type** and of the digest, so a change in required authority changes
  the digest and the callers rebuild (KILN21 §4.1), which is correct. Widening a scope is still a
  capability escalation under Spec 13 Layer 5.
- **No capability parameter means no authority**, as Spec 13's default deny says for an absent
  manifest. Attenuation (rule 18) happens in the caller before it passes a capability on.

### 2.3 Borrowed shapes (planned)

`view Lexeme of source: Text` declares a value that is a span of a parameter. In the model a view
is the pair `(start, end)` with `0 <= start <= end <= len(source)` and the observer `text(v)`;
equality is by span. Each lane maps it to its cheapest honest form:

| Lane | Generated form | Lifetime enforcement |
|---|---|---|
| Rust | `&'src str` inside a `Token<'src>`; the port method is generic over `'src` | the compiler |
| Go | a `string` slice of the input (no copy for strings) or `[]byte` subslice | convention; documented aliasing |
| TypeScript | `{ start: number, end: number }` plus a `text()` accessor over the source | none needed (indices) |
| Python | `(start, end)` plus `memoryview` for bytes | none needed (indices) |

A view never outlives its source in Rust. Elsewhere aliasing is a declared dimension (§2.5).

### 2.4 Error codes, append-only (planned)

```text
error LexError
  UNEXPECTED_CHAR = 1
  UNTERMINATED_STRING = 2
```

- Each case has an explicit, unique code. A new case takes a new number. Removing, renumbering or
  reusing a code is a `contract-break` (§8).
- An error value is its code plus declared fields (for example a byte offset). **There is no
  message field.** Text comes from a message catalog supplied by the composer, the KILN18 §3.5.1
  pattern (`tokens.go`, `messages.go`); the catalog is not part of the contract.
- Generated forms: a Rust `#[non_exhaustive]` enum; a Go named integer type with constants; a
  TypeScript `number` brand with a frozen constant object, never a closed union; a Python
  `IntEnum`. Callers must handle unknown codes (Rust enforces it; elsewhere a lint, planned).

### 2.5 Every observable dimension is decided (planned)

Every result of every operation is checked against this list. For each dimension the contract
either **promises** it (and vectors check it) or leaves it **open** (and doubles vary it, §4).
There is no third state: the `interface` checker refuses a `List` result with neither `ordered`
nor `unordered`.

| Dimension | Promise syntax (sketch) | Open by default? |
|---|---|---|
| Collection order | `ordered` (with the order stated: `by lexeme.start`) / `unordered` | `List` must say; `Set`, `Map` are unordered (VER04o) |
| Which of several errors is reported first | `first error: by position` | open |
| Error and diagnostic text | never promised (§2.4) | removed from the surface |
| Display and debug text of contract types | `display` with vectors, else no `Display` impl is generated | removed (Rust `Debug` stays: a known gap, §4.6) |
| Callback and visitor order and count | `calls visit: ordered, once per node` | open |
| Tie order in sorts | `ties: stable` | open |
| Identity and aliasing | `fresh result` (VER04 §6) / `shared` | open: doubles alternate fresh and shared where the lane can observe it |
| Float formatting | `F64` values are compared with VER04p `same`; text never promised | removed |
| Timing and interleaving (async) | `completes: in call order` | open: doubles delay and reorder completions |

Where a dimension can be **removed** from the generated surface, that is preferred over varying it.

### 2.6 Claims and vectors

Claims, examples, input contracts (`rejects ... with`), `ensures` and `bound` keep their VER04
meaning (today, specified). An `op` in a `port` may realise a `model` (VER33 §4.8), which gives the
oracle for properties and solver cases. Vectors are literal files; an expected output is never
computed by calling an implementation (KILN21 §5.1).

### 2.7 A sketch: `lexer-contract`

```text
warrant lexer_contract v2 profile interface

error LexError
  UNEXPECTED_CHAR = 1
  UNTERMINATED_STRING = 2

view Lexeme of source: Text

record Token
  kind: Nat
  lexeme: Lexeme
  line: Nat
  column: Nat

opaque Grammar sealed from contract.grammar-tools-contract.opaque.Grammar

port Lexer
  op tokenize(g: Grammar, source: Text) -> Result<List<Token> ordered by lexeme.start, LexError>
    first error: by position
    fresh result

claim spans_tile_the_source: ...      -- every byte is in a token or in declared skip text
```

Generated Rust, abridged:

```rust
pub trait Lexer {
    fn tokenize<'src>(&self, g: &Grammar, source: &'src str)
        -> Result<Vec<Token<'src>>, LexError>;
}
pub struct Token<'src> { kind: u32, lexeme: &'src str, line: u32, column: u32 } // private fields
impl<'src> Token<'src> {
    pub fn new(kind: u32, lexeme: &'src str, line: u32, column: u32) -> Self { .. }
    pub fn kind(&self) -> u32 { .. } // one accessor per field
}
```

A caller: `pub fn parse<L: lexer_contract::Lexer>(lexer: &L, ..)`. Today's `Token` owns a `String`
value and exposes public fields (`rust/lexer/src/token.rs`), and `LexerError` has only `message`,
`line` and `column`; moving to this contract is a breaking change, made once, in the pilot.

## 3. Generation

### 3.1 Per-language caller interfaces (planned)

| Lane | Port | Data | Handles (VER04n) |
|---|---|---|---|
| Rust | a trait; callers are generic over it | structs with private fields, constructors, accessors | private-field types; sealing per VER04n OL2 |
| Go | an interface | structs with unexported fields, `New...` functions, accessor methods | unexported fields |
| TypeScript | `.d.ts` interface | branded readonly interfaces with factories | branded types |
| Python | `typing.Protocol` | frozen, `slots`, keyword-only dataclasses with factories | sealed by VER04n's probe |
| Other lanes | follow the VER04i rollout order | | |

Each emitter is a slice (§11). A lane without one gives the contract an unknown digest for that lane
(KILN21 §3.2), and callers in that lane get no cutoff.

### 3.2 Shape rules (planned)

| Rule | Why (review C2) |
|---|---|
| No public fields; constructors and accessors only | Field additions break struct literals (Rust, Go unkeyed), exhaustive destructuring and keyword construction |
| An added field must declare a default; constructors keep their parameter lists and a builder sets the new field | Callers construct contract values to script stubs |
| Error codes non-exhaustive (§2.4) | New variants break exhaustive matches |
| A per-lane **forbidden-name list**: `then`, `toJSON`, `constructor`, `valueOf`, `toString`; Go `String`, `Error`, `Format`, `GoString`, `MarshalJSON`, `UnmarshalJSON`; Python dunders; Rust names of `std` prelude trait methods | These names change language protocols: thenables, serialisation, formatting |
| No `Deref`, no inherent methods on generated types beyond accessors, no blanket impls | Shadowing, E0034, inference breakage |
| The set of derives and standard-trait impls, and auto traits (`Send`, `Sync`), is declared in the contract and asserted statically | New impls break inference and overlap (E0119); auto traits leak |
| No `impl Trait` or bare `async fn` in generated signatures; return types are named | Auto traits leak through opaque returns |
| No `export *` in `.d.ts`; no glob re-export in Rust; a lint against callers' glob imports of contract crates (planned) | Ambiguous names are silently dropped (TypeScript) or collide (Rust) |
| Attributes (`#[deprecated]`, `#[must_use]`) come only from the contract | Under `clippy -D warnings` they break callers |
| Go comparability declared (`comparable`); generated types hold no locks | Adding a slice field makes a struct incomparable; `copylocks` |

### 3.3 What each kind of addition reaches

"Reaches" means: must be verified when the addition lands. KILN21 §4.2 verifies **direct callers on
every digest change** in r2; this table is what a later, per-class relaxation would rest on.

| Addition | Implementations | Doubles | Callers, once §3.2 is live |
|---|---|---|---|
| An operation on a port | yes (must implement) | regenerated | only if a caller bounds the same parameter by a second contract with an item of the same name: decidable from Warrant metadata (planned check) |
| A field with a default | yes (constructor) | regenerated | no, *because of* private fields and builders |
| An error code | yes | regenerated | no, *because of* non-exhaustive codes; in lanes without enforcement, only if the unknown-code lint is live |
| A type | no | regenerated | no, *because of* no glob re-exports and the caller glob lint |
| A derive or standard-trait impl | yes | regenerated | **yes**: inference can change; never additive-safe |
| An attribute | no | regenerated | **yes**, callers that use the item |
| A vector, claim or `ordered` promise | yes (must pass) | checked (§4.5) | no for type-checking; their tests already see the promise varied before it existed |
| A capability parameter or wider scope | yes | regenerated | **yes**: a signature change |

### 3.4 What remains of the surface gaps (review M3)

Callers see only generated code, so most of r1's per-language surface list disappears: no `pub
const fn` bodies, no generic bodies with logic, no inline helpers, no exported variables, no locks.
What remains: Rust layout (`size_of`, alignment, niches) of generated types is observable and is
declared **not promised**, with no check yet; `unsafe`, transmutes and reflection (Go `reflect`,
Python `inspect`, JavaScript property enumeration) read past any surface, covered only by the
capability analyzer's reach rules (VER29 §8, planned); Python `mock.patch("pkg.module.name")`
strings can still name an implementation module (a lint, planned).

## 4. Doubles and variation

### 4.1 The doubles (planned)

Generated from the contract, in a companion target of the contract package, in every lane:

| Double | What it does |
|---|---|
| **Stub** | The test scripts responses by exact input: `when(input).returns(output)`. Every scripted output is checked against the contract when it is scripted (types, `ensures`, promised dimensions); an illegal one fails the test. |
| **Spy** | Records every call (inputs, order, count) for assertions and for §6. |
| **Mock** | A stub plus expectations on calls; unmet expectations fail. |
| **Hostile double** | Unscripted. Returns adversarial but contract-legal results: boundary values, every error code the operation may return, every open dimension varied; and where the op realises a `model`, results from the model on perturbed-but-legal paths. |
| **Conformance shim** | Wraps a real implementation (§4.4). |

Stateful protocols (VER04m mode P) generate doubles that enforce the protocol's call alphabet; an
out-of-protocol call fails.

### 4.2 The variation schedule (planned)

Each test that constructs a double runs once per **schedule**. A schedule fixes, for every open
dimension, how each call's result is varied.

1. **Deterministic adversarial schedules first**, in this order: reversed; rotated by one; sorted by
   the "wrong" key (the reverse of any order a caller might guess: descending, or by a different
   field); and, where contract-legal for the call, empty and singleton results; every declared
   error code once.
2. **Then `K` random schedules** from seeds. **Recommendation: `K = 3` in pull requests**, the seeds
   derived from the contract digest and the test's name, so a pull request's result is
   reproducible; **`K = 32` fresh seeds** in the scheduled and `ci-full-build` runs.
3. **Budget.** Only tests that use a double are repeated. The repeats may add at most 120 s per
   package in a pull request. A package over budget declares a smaller `K` in its metadata, and the
   report prints `K reduced to k`, never silently.

### 4.3 Seeds and replay (planned)

The seed is a parameter of the double's constructor, never an ambient random source (CLAUDE.md rule
17). The generated test harness is the test program's composition root: it receives the seed from
the runner and passes it in. Every failure prints the seed, the dimension varied and its value, and
a one-line replay command. A seed that found a failure in a full build is appended to the caller's
committed seed list, so pull requests replay it from then on.

### 4.4 The conformance shim at composition roots (planned)

Callers' unit tests never touch a real implementation, but composition roots run integration tests
against one. There the root wires `Conforming<Impl>`, a generated wrapper that implements the same
interface. For each call it:

1. checks the real result against the contract (types, `ensures`, promised dimensions, legal error
   codes) and fails loudly on a violation;
2. re-scrambles every open dimension with the injected seed before returning;
3. records the boundary call for §6, in full builds.

So an application relying on the real code's incidental order fails too. The shim exists only in
roots' integration-test builds; the production wiring of a root names the implementation directly
(a lint that the shim never appears in a shipped artifact, planned, in the style of VOS02 SH16).

### 4.5 Doubles stay honest (planned)

The contract vectors and claims run against **every generated double**, as against every
implementation. A double that varies a dimension the contract promises, or returns an illegal
value, fails its contract's own build. Each double also carries negative controls: a sabotaged
double (one that breaks a promised order, or returns an undeclared code) must be rejected.

### 4.6 What this does not make impossible

The claim is narrower than O1 and O6: **reliance on any declared-open dimension fails in the
caller's own pull request**, turning silent reliance into a visible failure.

| Route left open | Layer that covers it | Status |
|---|---|---|
| Reliance no test observes | Consumer vectors (§6), mutation gate (§7), the uncut `main` run (KILN21 §8.1) | partly; otherwise a gap |
| Performance, memory, complexity | `bound` claims (VER20) where declared; microbenchmark budgets (VER07) | not contract unless declared; gap |
| Panics and aborts | Only when modelled (`rejects`, VER33 §4.8 `panic_messages`); the hostile double raises declared panics | undeclared panics: gap |
| Dimensions nobody enumerated | The generator varies by **type**: every collection not declared `ordered`, every `Set`/`Map` iteration, every value not declared stable | dimensions outside the type system (for example allocation identity in collected languages): gap |
| Rust `Debug` text of contract types | none | gap; a lint against comparing `{:?}` output to literals, planned |
| Side channels: logs, files, environment | Capability-gated: a library can emit only through an injected capability (for example KILN18's `Recorder`), whose own doubles vary; the analyzers of Spec 13 Layer 4 and VER08 look for escapes | partly |
| Reflection, `unsafe` | VER29 §8 reach rules | planned |

### 4.7 Flakiness policy

A failure that depends on the seed is a real reliance bug. It is **never** retried away,
quarantined or skipped. The pull-request seed set is fixed, so a pull request's result is
reproducible; a new seed reaches pull requests only through §4.3's committed list.

## 5. Implementations and the test armory

### 5.1 Binding and realization

An implementation package binds the contract's ports with today's binding vocabulary (VER04 §6,
VER04d; rung A0 of VER33), and may declare that an `op` realises a `model` (VER33 §4.8). Its kind
is VOS02's `production`, `reference` or `any`. A `reference` implementation is not a test double
(KILN21 §2.2). In Rust it implements the generated trait; in Go it satisfies the interface; in
TypeScript and Python it is checked against the `.d.ts` and the Protocol.

### 5.2 The generated stub (planned)

`contract new-impl <contract> <lane>` generates an implementation whose every body returns a typed
`Unimplemented` error (a reserved code outside the contract's own). The whole armory compiles and
runs against it on day one, and everything fails. The stub is an implementation of kind
`production` that no profile may ship until its focus report is clean.

### 5.3 The armory

| Kind of test | Generated from | Where it runs | Status |
|---|---|---|---|
| Unit tests and portable vectors | claims, examples, vector files | the implementation's contract suite, every lane | today for bound `op`s: VER04h, VER04i, `warrant-grammar` `evidence.rs`, `vectors.rs`; planned for ports |
| Property tests | claims | contract suite | today: VER04h (superseding VER04f's helper), VER05 engines |
| Coverage-guided fuzzing, hostile inputs | input contracts (`hostile`, `rejects`) | contract suite, full builds | today: VER06 and lane bindings, VER04h fuzz suites |
| Exhaustive tests | claims over small domains | contract suite | today: bounded-exhaustive (VER04h); `domain: full` planned (LV-007d, VER33 §1.2) |
| Solver-chosen cases, bounded model checks | claims, input contracts | contract suite; `bounded(k)` only on a lane with WIR | planned: VER34 (rung A1) |
| Kernel proofs | the model (rung A2) and lifted code (A3) | proof jobs | planned: VER33 §5, §8; A3-WIR has a Rust-subset front end today |
| Integration tests | the conformance shim | composition roots | planned: §4.4 |
| Mutation gate | the implementation's source | the implementation's verify set | planned: §7 |
| Doubles for callers | the contract | callers' unit tests | planned: §4 |
| Consumer vectors | stubs, spies, roots | the implementation's contract suite | planned: §6 |

### 5.4 The focus report (planned)

A generated report, one per implementation and lane, in two renderings from one record: JSON for
agents (`contract-focus/1`) and a short human summary. It is ordered to say where to work next:
**failures first, grouped by operation**, then unproven, then passing. Per claim and operation it
gives:

- status: pass, fail, or unproven (with the rung reached, VER33 §1.5);
- which kinds of test failed (§5.3 rows);
- the smallest failing vector or counterexample, from the solver or fuzz shrinking, with replay;
- coverage holes: lines and branches no test reaches;
- surviving mutants (§7), each with its location and the mutation.

### 5.5 Partial adoption

Nobody is forced to adopt generated interfaces, code generation or proofs (VER33 D2). Existing code
binds through A0 and gets every row of §5.3 that exists for `op`s today, without being regenerated.
Contract packages are what *cutoff* needs (KILN21), not what testing needs.

## 6. Consumer-recorded vectors (review C1; planned)

Callers' tests see only doubles, so a caller's expectations of `P` must reach `P` some other way.
Three sources, each stored as literal vector files **in the consumer's package**, owned by the
consumer, registered with the contract, and replayed against the head implementation in its verify
set:

| Source | Recorded | Replayed as |
|---|---|---|
| Stub scripts (`when(input).returns(output)`) | at the caller's test run, every PR | `input → output`, compared modulo the open dimensions. A mismatch is either a fiction in the caller's test or a regression in `P`; both fail until triaged |
| Spies | the inputs callers actually pass | inputs only; the implementation's result is checked against the contract's predicates |
| Composition-root integration runs (via the shim) | in full builds only | `input → real output`, compared modulo the open dimensions |

Rules: records are deduplicated by input digest, shrunk, and capped per consumer (default 1,000
vectors); a refresh is a reviewed commit to the consumer's package; the implementation's owner
cannot delete them (§8). Grammar front ends' existing tests move here (KILN21 §2.5).

**Why this holds when callers only see doubles.** Drift has two directions. A double that promises
more than the real implementation is caught by §4.5 (vectors against doubles). A caller whose stub
scripts a behaviour the real implementation lacks is caught by the replay above. What remains
uncaught is behaviour that no stub scripted, no vector states, and no root exercises; §7 measures
how much of that matters.

## 7. The mutation gate (planned)

Mutants of the implementation that compile are generated (`cargo-mutants` for Rust, not used in the
repository today; other lanes per slice). An implementation-only mutant leaves the contract digest
unchanged by construction. The gate counts mutants killed by the **contract suite alone** (vectors,
consumer vectors, properties and fuzzing at a fixed budget), not by the implementation's private
unit tests. A contract is eligible for cutoff when at least **95%** are killed (KILN21 §12).
Equivalent mutants are listed with a reason and reviewed. Survivors appear in the focus report.
Precedent: VER04n §11's sabotage controls and TF01's sabotage runner.

## 8. Contract-change governance (review H6; planned)

| Change | Requirement |
|---|---|
| Adding a vector, claim or promise | ordinary review; the digest changes and KILN21 §4.1 applies |
| Removing or weakening a vector (deleting it, loosening an expected output, `ordered` to `unordered`, widening a `rejects`) | CODEOWNERS approval plus the `contract-break` label; cutoff revoked for the next 10 merges touching the contract |
| Removing, renumbering or reusing an error code | as above |
| Touching a consumer's recorded vectors | the consumer's owners only |
| A change the tools cannot attribute to items | every item counts as changed |
| Widening a capability scope | additionally Spec 13 Layer 5 approval, as today for escalation |

The digest covers every file the contract suite reads (KILN21 §3.1).

## 9. Retiring `required_capabilities.json`

### 9.1 What the files hold (survey of `origin/main` at `1310aee3da8`)

4,395 files: 4,311 under `code/packages`, 75 under `code/programs`, 12 under `code/specs`, 1 under
`code/tests`. (The brief's 4,324 is the count without `code/programs`.) Counted with a JSON reader
over every blob:

| Responsibility | Fields | Files |
|---|---|---|
| Host-authority grants | `capabilities` objects of `category`, `action`, `target`, `justification`: 1,329 objects (982 in packages, 274 in programs, 71 in specs, 2 in tests); plus 317 string-form entries | 683 files grant anything |
| No authority at all | empty `capabilities`, or an empty bare list | 3,533 + 151 = 3,684 |
| Toolchain and dependency facts | `dependencies`, `local_dependencies`, `min_version`, `test_framework`, `grammar_tools`, `requires`, `language(s)`, `tools`, `runtime`, `optional`, per-language keys | about 30 |
| Lint exceptions | `banned_construct_exceptions` | 8 |
| Schema drift | 158 bare lists; 41 use `required_capabilities`, 6 `abilities`, 1 `permissions` (an object); 2 (`csharp/sql-planner`, `fsharp/sql-planner`) hold authority in top-level `network`, `filesystem`, `subprocess` keys | 208 |

### 9.2 Where each responsibility goes

| Responsibility | Destination |
|---|---|
| A library's authority | capability parameters of its contract's operations (§2.2) |
| An application's authority | the composition root's grant list: what it acquires from the host and which contracts it hands each capability to, attenuated (planned; a Warrant `assembly` declaration, or VOS02's profile manifest where one exists) |
| Toolchain and dependency facts; the package's **role** (KILN21 §2.1) | package metadata read by the build tool (BUILD is generated in the Kiln goal) |
| Lint exceptions | the analyzer's configuration, still signed under Spec 13 Layer 3 |
| `package`, `version`, `$schema` | dropped: identity is the build tool's |

Consumers of the JSON today: `ca-capability-analyzer`, `capability-cage-generator` (Go),
`required-capabilities-compiler` (Rust), VER23a's generated modules, and the BUILD-time checks of
Spec 13 Layer 4. During migration each reads a **generated** JSON produced from the new sources
(build output, never committed), and VER04z G5's cross-check becomes "the generated JSON equals the
committed one" until the committed one is deleted.

### 9.3 The ratchet

Not a flag day. A committed baseline of sites (KILN18 §3.4's shape) counts, per field: files that
exist; grant entries; non-authority fields; drift shapes. Each count may only fall. Order:

1. normalise drift (bare lists, `required_capabilities`, `abilities`, `permissions`, top-level
   authority keys) to schema v1, so every later step reads one shape;
2. delete the 3,684 files that grant nothing, once the analyzer and scaffold generators treat an
   absent file as zero authority (Spec 13 already says it is);
3. move toolchain fields and lint exceptions;
4. move grants, contract by contract, as packages adopt contracts; an application's grants move to
   its root.

## 10. Notes for other specifications (2026-12-22)

No other spec is rewritten here. Each should carry this note.

| Spec | Note |
|---|---|
| VER33 | §4.5 is unchanged for the algorithm profile. A second profile, `interface`, admits effects as declared capability parameters and `port` declarations (VER36 §2). The armory of VER36 §5.3 is rung A0 to A3 applied to ports. |
| VER29 | §3.1 gains references to contract-package items, `contract.<pkg>.<Item>`, which name and never re-publish. KILN21 r2 replaces §11's "full rebuilds follow the Cargo graph" for contract-backed packages. |
| VOS02 | Its vocabulary (contract package, `production`/`reference`/`any`, profile) is adopted repository-wide. Its hand-written Rust traits may later be generated from Warrant `port`s; R1 to R9 are unchanged. |
| Spec 13 | Layer 1's manifest is being retired by ratchet (VER36 §9); authority moves into contracts and composition roots. Default deny, Layer 3 exceptions and Layer 5 approvals are unchanged. |
| VER04 | §1's "capabilities need later profiles" is answered by the `interface` profile; syntax outside it is still rejected. |
| VER04z | G4 is specified by VER36 §2; G5 generalises to every lane (VER36 §3). §1's "`required_capabilities.json` stays as the grant manifest" (2026-12-17) is superseded by the owner's direction of 2026-12-22. |

## 11. Slices

Each is one pull request of about 100 to 400 lines, with its own tests and negative controls.

| # | Slice | Depends on |
|---|---|---|
| I1 | Grammar: `profile interface`, `port`, `view`, error codes, `ordered`/`unordered`, `cap` parameters, in `code/grammars/warrant/*` with corpus cases (VER04c rules) | — |
| I2 | Checker: the dimension rule of §2.5; append-only codes against the base revision; forbidden names | I1 |
| I3 | Go front end accepts the same fixtures (VER04z G4) | I1 |
| I4 | Rust interface emitter with §3.2 shape rules and static assertions | I2 |
| I5 | Rust doubles: stub, spy, mock | I4 |
| I6 | Rust hostile double and the variation schedule (§4.2, §4.3) | I5 |
| I7 | Vectors against every double, and sabotaged-double negative controls (§4.5) | I6 |
| I8 | Conformance shim and boundary recording (§4.4) | I6 |
| I9 | `new-impl` stub generator (§5.2) | I4 |
| I10 | Focus report, JSON and summary (§5.4) | I7, I9 |
| I11 | Consumer vectors: record, store, replay (§6) | I5, I8 |
| I12 | Mutation gate for Rust (§7) | I10 |
| I13 | `lexer-contract` and `grammar-tools-contract` (pilot, KILN21 S2) | I4 to I8 |
| I14 | Go emitter and doubles (VER04z G5) | I3, I7 |
| I15 | TypeScript emitter and doubles | I7 |
| I16 | Python emitter and doubles | I7 |
| I17 | Governance checks: `contract-break` label, vector-removal detection (§8) | I2 |
| R1 | Survey tool and ratchet baseline for `required_capabilities.json` (§9.3) | — |
| R2 | Normalise drift shapes | R1 |
| R3 | Delete zero-authority files; analyzer and scaffold treat absence as empty | R2 |
| R4 | Move toolchain fields and lint exceptions | R2 |
| R5 | Capability contracts (`fs.read` first) and the generated compatibility JSON | I4 |
| R6 | Grants move into contracts and roots, per package | R5, I13 |

## 12. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | Should `K` be 3 in pull requests and 32 in full builds? | Yes, with the 120 s per-package budget. |
| Q2 | Are consumer-recorded vectors committed? | Yes: they are expectations, and generating them at build time would let them drift. Refreshed by a reviewed commit. |
| Q3 | Does a composition root declare its grants in a Warrant `assembly`, or in a profile manifest? | Warrant `assembly`, so one language holds all authority; VOS02 profiles keep theirs. |
| Q4 | Must every library with a dependent get a contract, including pure utilities? | Yes as the target; the KILN21 ratchet paces it. |

## 13. Non-claims

- Variation makes reliance on open behaviour visible in the caller's pull request. It does not make
  Hyrum's law impossible (§4.6).
- Generated doubles are only as honest as the contract and its vectors (§4.5).
- A green armory is `tested` (VER31 rung 1) unless a lifter raises it (VER33 §1).
- Every count in §9.1 is from one revision and will drift; the ratchet recounts.

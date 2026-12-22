# VER36 — Warrant interfaces and contract packages

| | |
|---|---|
| **Status** | r6. Revised after adversarial review rounds 2 to 6 and the owner's decisions 1 to 13 of 2026-12-22. Specification only; nothing here is implemented. Earlier revisions: r1 `b3d2b24ccfb`, r2 `e6231b6f457`, r3 `bca774a22aa`, r4 `ac170f1c188`, r5 `ee348ebed7b`. |
| **Layer** | The specification language and its generators: the interface face of Warrant, beside VER33's algorithm face. |
| **Builds on** | [VER04](VER04-warrant-language.md) and its family: VER04j (v1, WX-G, WX-H), VER04l (`v2`, `Text`), VER04m (stateful objects), VER04n (opaque types), VER04o (collections), VER04z (G4 `port`, G5 Go emitter, G6 SourceControl). Also [VER33](VER33-warrant-algorithm-definition-language.md), [VER29](VER29-layer-contract-linking.md), [VER13](VER13-assumption-catalogue.md) (non-claims), [VER26](VER26-ct-compare-pilot.md), [VOS01](VOS01-component-contract-model.md), [VOS02](VOS02-interface-contracts-and-profile-linking.md), [Spec 13](13-capability-security.md), [VER00](VER00-verified-shipping-program.md) §8.6, [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4 and §3.5.1, and [KILN19](KILN19-source-control-port.md). |
| **Companion** | [KILN21](KILN21-interface-cutoff.md) r7 covers what the build does with contract digests, including the single cutoff-eligibility predicate (KILN21 §4.5). |
| **Amends** | Nothing by rewriting. §10 lists short dated notes. |

Every rule is marked **today** (it exists and is cited) or **planned**. Warrant fragments are
**sketches**: no checker has run them. Counts are from `origin/main` at `21f11a3cd44` (r4) or
`c6ac4484d17` (r5) as stated.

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
>
> **O11.** "More importantly please make sure that Warrant generator provides you with tests for
> common CWE classes and make sure that they also pass"

**Owner answers.** After round 2: adopt per-caller views; commit generated code with a regeneration
check. After round 3 (decision 8): the promise is "**cannot break any test above it**"; the cutoff
pilot is `vos-sched-contract`; SourceControl remains the language pilot. After round 4 (decision 9):
the cutoff pilot is chosen by measured criteria and approved by the owner. After round 5 (decision
11): the pilot is re-measured across four lanes. Decisions 12 and 13: the cutoff pilot is
`typescript/logic-gates`, which moves the TypeScript lane (I16a to I16d) ahead of Rust (KILN21
§12.1).

### 0.2 The goals

1. **A package's edit that keeps its contract green cannot break any test above it** (O10), within the
   scope KILN21 §0.2 defines (KILN21 §4.5's eligibility predicate holds).
   Callers' tests see only views and doubles. Shipped behaviour is checked separately, by the
   armory (with the CWE suite), consumer vectors, output-space coverage and roots' integration tests.
2. **A new implementation arrives with its full test suite already generated** (G). One contract
   yields each lane's interface, every caller's doubles, every implementation's armory, and bridges
   (O9).
3. **The armory includes generated tests for the CWE classes the contract's shape admits, and
   passing them is part of conformance** (O11, §5.7).

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| V1 | Interfaces are **Warrant, extended**; there is no new IDL. The construct is VER04z G4's `port`. | 1, 2 |
| V2 | There is one lane-neutral source per contract. Per lane, **three packages** hold only committed generated code: `-contract`, `-contract-doubles` and `-contract-armory`. | 2.1 |
| V3 | Effects are **declared, not modelled**. Authority is a typed capability handle parameter; scopes live only in roots. | 2.2 |
| V4 | Every observable dimension is **decided**: either promised and checked, or open and varied. | 2.5 |
| V5 | Callers depend on an **enforced per-caller view**. Its digest is a behaviour descriptor of what they observe; enforcement is a type-obligation analysis, and a whole-value operation observes every field, transitively. | 3.3 |
| V6 | Callers test against **per-operation generated doubles** that vary open dimensions from an injected seed. | 4 |
| V7 | Cross-language use goes through a generated **bridge**. The bridge receives the foreign module as a capability, and passes the vectors and the CWE suite. | 3.6 |
| V8 | `required_capabilities.json` is retired by ratchet, **if the owner confirms** (Q1). | 9 |
| V9 | Adoption stays partial (VER33 D2). | 5.5 |
| V10 | Rust callers are **generic over views**. VOS class K contracts use a `no_std`, no-alloc, no-`dyn` profile. | 3.5 |
| V11 | The **CWE suite is a conformance gate**. Applicability is derived from the contract. Observers sit outside the subject and measure work deterministically. Every test has a negative and a positive control, and every enumerated parameter-dependent site a reachability witness. "Not applicable" requires a VER13 non-claim; anything unwitnessed is unproven. | 5.7 |


## 1. What Warrant has and lacks

| Needed | Today | Gap |
|---|---|---|
| Types, records, variants, `Option`, `Result`, finite errors | VER04 §3; VER04j | none for values |
| Opaque handles; stateful protocols | VER04n; VER04m modes E and P (specified) | none in design |
| Ordered versus unordered results | `List` is ordered; `Set` and `Map` are unordered, with an order-independence obligation (VER04o CM1, CL3) | a `List` whose order is not promised |
| An interface declaration | **None.** `op` binds an existing export (VER04 §6). VER04z G4 plans `port`. | the construct |
| Interface emitters | **None.** Warrant "produces tests, never implementations" (VER33 §3.1). VER04z G5 plans a Go emitter. | emitters in every lane |
| Capabilities as parameters | VER04 §1: "capabilities need later profiles. Their syntax is rejected"; VER33 W0805 refuses `effect` and `io` | capability handles |
| Borrowed shapes | Binding vocabulary only: VER04n OL1 `backing`; VER04s `value=borrow` | a model-level `view` |
| Stable error codes | `error E = A \| B` has no numbers (VER04 §3) | explicit, append-only codes |
| CWE-class tests | Hand-built per pilot: WX-H (CWE-789), WX-G (CWE-193), VER26 (CWE-208), parser depth (CWE-674) (§5.7.1) | derivation from the contract's shape |
| Header | Only `v1` is admitted (VER04j W0101); `profile` requires `v1` (W0801); VER04l specifies `v2` (planned) | `v2` together with `profile interface` |

## 2. Contract packages

### 2.1 Layout (planned)

**One source.** Each contract has one Warrant file, `code/specs/<name>-contract.warrant`, with the
header `warrant <name>_contract v2 profile interface`. Its vector files sit beside it, under
`code/specs/<name>-contract/vectors/`. The generator copies them into each lane, under the
regeneration check, so lanes cannot diverge (round 3, L-9).

**Three packages per lane** (round 3, H-4). Each package holds only committed generated code.

| Package | Holds | Digest (KILN21 §3.1) | Who may depend on it |
|---|---|---|---|
| `<name>-contract` | the interface | `I` | anyone |
| `<name>-contract-doubles` | per-(type, field) value generators, per-operation behaviour descriptors and schedules, the conformance shim | `D`; the descriptors feed each caller's `V` | test targets only (roots' and test assemblies' test targets included); never a shipped target |
| `<name>-contract-armory` | the suite, the vectors, copies of registered consumer vectors, the CWE suite and its fixtures | `S` | test targets of implementations and bridges only; it may itself depend on test infrastructure (simulated hosts, observers) |

**No `cfg` and no features** in any of the three: the split is what keeps test code out of
production builds in every lane. VOS02's **hand-written** contract crates (`vos-sched-contract`) are
grandfathered until generated. **BUILD files are committed for now** (the build tool discovers
packages by them; round 3, L-4). **Cross-contract references** use `contract.<pkg>.item.<Item>`,
distinct from VER29's claim ids, and never re-publish (VER04n OF2).

### 2.2 Operations and capability parameters (planned)

```text
op load_grammar(file: cap fs.read_file) -> Result<Grammar, LoadError>
```

Authority is a **typed, attenuated handle, with no path, glob or host name**. The `interface`
profile gives the effect no semantics; vectors run against a simulated-host backend (VER00 §8.6.1).
The scope (one exact file, CLAUDE.md rule 18) appears only in the root's grant (§9.2), which
attenuates before passing the handle in (VER00 §8.6.4: "Handles are descriptors, not path
prefixes"); the checker refuses a path, glob or host literal in a library contract. `fs.read_file`
names a host-service contract whose backend is wired only at a root. A capability parameter is part
of each viewing caller's `V`; widening a root's grant needs Spec 13 Layer 5 approval.

### 2.3 Borrowed shapes (planned)

`view Lexeme of source: Text` declares a span of a parameter: in the model `(start, end)` with
`0 <= start <= end <= len(source)`, plus `text(v)`. A bridge may copy it unless the contract says
`copy at boundary: refused`, which makes the operation unbridgeable. Generated as `&'src str` in
`Token<'src>` (Rust), a substring (Go), or `(start, end)` with a `text()` accessor (TypeScript,
Python).

### 2.4 Error codes, append-only (planned)

```text
error SourceControlProblem
  INVALID_LIMITS = 1
  ...
  OUT_OF_ORDER = 22
  QUERY_MISMATCH = 23
  NOT_PORTABLE = 24
```

The numbers mirror today's: `go/source-control`'s `Problem` is a `uint8` `iota` with 24 cases after
`ProblemNone` (`diagnostics.go`). The generated stub's reserved `Unimplemented` code is the maximum
of the code type (255 for a `u8`-backed type), never reused (round 4, L-14). Each case has an explicit, unique code; removing, renumbering or
reusing one is a weakening (§8); each operation lists the codes it may return. An error value is a
code plus declared fields, with **no message field**: text comes from a catalog the composer supplies
(KILN18 §3.5.1, KILN19). Generated as a `#[non_exhaustive]` enum (Rust), a named integer type (Go), a
`number` brand with a frozen object (TypeScript) or `IntEnum` (Python). **TypeScript throws** (round 6,
M-15): `Result<T, E>` becomes a return of `T` or a thrown, frozen `ContractError` carrying `code` and
the declared fields, whose `message` is the code's name and never holds input (CWE-209). Callers
assert on `code` (`assert.throws(f, { code })`), never on text; `typescript/logic-gates` throws in 38
places with input in the message, migrated in KILN21 S3a. Opening KILN19's closed `Problem` needs a
KILN19 amendment note (§10). `lexer::token::LexerError` has only `message`, `line` and `column`, and
`lexer`'s own tests assert on message text.

### 2.5 Every observable dimension is decided (planned)

The checker refuses a `List` result that is marked neither `ordered` nor `unordered`.

| Dimension | Promise (sketch) | If open |
|---|---|---|
| Collection order | `ordered by path` / `unordered` | `Set` and `Map` are always open |
| The first of several errors | `first error: by position` | varied |
| Determinism | `deterministic` | equal calls may differ |
| Error and diagnostic text | never promised | removed |
| Display text | `display` with vectors | no `Display` impl |
| Callback order and count | `calls visit: ordered, once per node` | varied |
| Tie order | `ties: stable` | varied |
| Identity | `fresh` / `shared` | alternated where it is observable |
| Float text | values compared by VER04p `same` | removed |
| Async timing | `completes: in call order` | varied in **virtual time** |

Open dimensions are varied in stub-scripted outputs too.

### 2.6 Claims and vectors

Claims, examples, `ensures` and `bound` keep their VER04 meaning; a `port` operation may realise a
`model` (VER33 §4.8); vectors are literal, never computed by calling an implementation.

### 2.7 A sketch: the SourceControl pilot (KILN21 S2a)

This restates `go/source-control`'s shape as it is today:

```text
warrant source_control_contract v2 profile interface

record Limits                                -- every field positive (Limits.Valid)
  max_changes: Nat
  max_path_bytes: Nat
  max_input: Nat
variant ChangeSet                            -- EverythingChanged is the fail-closed answer
  everything
  exact(changes: List<Change> ordered by path)   -- NewChangeSet sorts bytewise, merges duplicates
record Change
  path: Text                                 -- ValidatePath: portable segments, NFC
  kind: ChangeKind
port ChangeProvider
  op changes(q: Query, limits: Limits) -> Result<ChangeSet, SourceControlProblem> fresh
    first error: by position
```

About 1,000 lines of logic live in the port today; KILN21 S2b moves them into an implementation or
into promises plus vectors. The contract is CWE-rich (§5.7): `Limits` gives 400 and 770; paths give
22 (`AbsolutePath`, `DotSegment`); control characters give 117 and 150; the change-list parser gives
20 and 1333.

## 3. Generation

### 3.1 Per-language interfaces (planned)

| Lane | Port | Data |
|---|---|---|
| Rust | a trait | private-field structs, constructors, accessors |
| Go | an interface | unexported fields, `New...`, accessors |
| TypeScript | a `.d.ts` interface | branded readonly types with factories |
| Python | a `typing.Protocol` | frozen, slotted, keyword-only dataclasses |

A lane without an emitter gives its callers no cutoff.

### 3.2 Shape rules (planned)

| Rule | Why (round 1, C2) |
|---|---|
| No public fields; added fields have defaults and are set through builders | literals, destructuring, unkeyed literals |
| Non-exhaustive codes | exhaustive matches |
| Per-lane forbidden names (`then`, `toJSON`, Go `String` and `Error`, Python dunders, Rust prelude trait method names) | they change language protocols |
| No `Deref`; no blanket impls except generated view impls | shadowing, E0034 |
| Derives and auto traits declared and statically asserted | inference, E0119, leaks |
| No `impl Trait` or bare `async fn` in signatures | auto traits leak |
| No `export *` or glob re-exports; a lint against callers' glob imports | silent drops, collisions |
| Attributes only from the contract | `clippy -D warnings` |

### 3.3 Per-caller views (planned; owner decision)

**Where a view lives** (round 3, M-2; round 4, L-13): in the caller's own package or program, per
lane, `code/<packages|programs>/<lane>/<caller>/uses.warrant`; not VER29's
`code/specs/<caller>.warrant`, which every lane shares. A viewed operation's signature types are
**implicitly viewed** as opaque names (round 4, L-5); their fields are viewed only when listed. **The
type of a viewed field is viewed** the same way, together with its cases if it is a variant or enum,
because doubles may return any of them (round 5, M-5).

```text
uses contract.source-control-contract.item.ChangeProvider.changes,
     contract.source-control-contract.item.Change.path,
     contract.source-control-contract.item.SourceControlProblem
```

The generated view module is committed in the caller's package: a Rust view trait with a blanket
impl over the full trait, forwarding by UFCS; a Go interface; a TypeScript `View<T, K>` type; a Python
Protocol.

**`V(C, K)`** (KILN21 §3.1) covers:

- the generated view code;
- a canonical **behaviour descriptor** of the doubles projected onto viewed paths: each viewed
  operation's signature, its codes, open dimensions and schedules, and a **generator id** per viewed
  field path, never the doubles' code bytes. The generator id is SHA-256 of the canonical description
  that determines the generator's output: the field's type closed transitively over named types, its
  constraints, its open dimensions and the doubles-runtime version (round 5, M-5). Doubles are
  assembled from per-(type, field) generators, so a new field changes no viewed descriptor.
- the promises, codes and claims that constrain viewed items, projected onto them. Vectors are
  excluded, because they do not change what doubles do.
- the full trait header;
- for each record `T` used **whole**, `T`'s full field list and declared derives, **closed
  transitively** over the field types of whole-used records: `==` on `Change` also compares
  `Change.meta`, so a field added to `Meta` reaches every whole-value user of `Change`.

The hostile double draws per **field path**. View bytes are a **pure function** of these inputs.

**Whole-value operations use every field** (round 4, H-3), and they are found by a **type-obligation
analysis**, not a list of idioms (round 5, M-6). Generated records get `PartialEq`, `Hash`, `Debug`,
`Serialize` and lane equivalents **only when the contract declares them** (§3.2).

| Lane | What views `T.*` | Read from |
|---|---|---|
| Rust | every trait obligation `T: Tr` selected for a contract record `T` where `Tr` is a declared derive or generated impl not proven field-blind (`Clone`, `Copy`, `Default` are; round 6, L-11), including obligations arising transitively inside standard-library and third-party generics: `assert_eq!` on `Vec<T>` or `Option<T>`, `HashSet<T>`, `.contains`, `.sort`, `.dedup`, `Result::unwrap` (`E: Debug`) and `unwrap_err` (`T: Debug`) | the rustc driver's selected obligations (I13d) |
| Go | for a type containing a contract record (directly, or through a pointer, slice, array, map, channel or struct field): converting a value to `any` or to an interface that is not a generated view interface, at a call, assignment, return or composite literal (`reflect.DeepEqual`, `testify`, `cmp.Equal`, `fmt`, `encoding/json`); instantiating a type parameter with it under a constraint that is not a view interface (`slices.Contains`, `slices.Equal`, `maps.Equal`, user generics); using it as a map key; `==` on it (round 6, M-14) | `go/types` conversions and instantiations (I9b) |
| TypeScript | every value of the full generated type: a projection is a distinct type `View<T, K>`, and callers may import only view factories (round 6, M-14) | the tsc checker's types (I16d) |
| Python | every value not provably produced by a view factory in the same function | `ast` origin analysis |

**Conservative fallback.** An obligation or conversion the analysis cannot resolve (an unresolved
generic, `dyn Any`, `unsafe`, reflection by name, an untyped `interface{}` chain) views `T.*`; an
analysis that fails or did not run makes `V` unknown.

**Enforcement** (round 3, H-3; round 4, H-3, L-4). A shared record exposes every accessor, so naming
types is not enough.

| Lane | Check |
|---|---|
| Rust | a type-aware **use check**: a rustc driver that lists every contract item `C` resolves (methods, fields, constants, trait items) plus the obligations above, and fails if one is outside the view. Planned; feasibility and cost unmeasured. |
| Go | the same over `go/types`, with the conversions above |
| TypeScript | doubles **and view factories** return `View<T, K>` values, frozen objects carrying only viewed keys; a use check over the tsc compiler API lists resolved contract members, tests included, since tests run under `--experimental-transform-types`, which strips types unchecked; a lint refuses `any`, `as unknown as`, `@ts-ignore`, `@ts-expect-error` and deep imports, and the generated `package.json` has an `exports` map (round 6, M-15) |
| Python | doubles **and view factories** return runtime projections (slotted objects with only viewed attributes); a lint refuses `getattr` with a non-literal name |

A check that did not run makes `V` **unknown** (KILN21 §3.3). The negative controls:

- a caller using an undeclared accessor;
- per lane, a whole-value use followed by a field addition, which must be re-verified:
  `assert_eq!(vec_of_records, …)` (Rust); `assert.Equal(t, rec, …)`, `slices.Contains` over records
  and a record map key (Go); `toEqual` on a full-factory value, and `as unknown as View<…>`
  (TypeScript);
- a nested record gaining a field, which must re-verify a whole-value user of the outer record.

No view means `V = I`, the migration default.

### 3.4 What each addition reaches

| Change to contract `K` | Implementations, bridges, roots | Callers |
|---|---|---|
| A new operation or type | yes | **none**: no descriptor or view changes |
| A new field of record `T` | yes | only callers that use `T`, or a record containing `T`, whole |
| A new case of a viewed variant or enum (round 4, L-6) | yes | callers viewing it: doubles can now return it |
| A new error code for an operation | yes | callers whose view names that operation |
| A new derive, impl or attribute on a viewed item | yes | callers viewing the item |
| A signature or capability change of a viewed operation | yes | callers viewing it |
| A promise or claim constraining viewed items | yes | callers viewing those items |
| A vector, or anything about unviewed items | yes | none |

The "none" rows rely on private fields with builders, non-exhaustive codes, UFCS forwarding, no glob
re-exports, the forbidden names, declared derives and view enforcement, each with a negative control
(I4b). What remains: Rust layout (`size_of`) is observable, not promised and unchecked; `unsafe` and
reflection go through VER29 §8; Python `mock.patch` strings can name modules (a lint is planned).

### 3.5 Rust dispatch, cheap contracts and VOS class K (round 3, M-1)

**Generic view bounds are the Rust default** (`<H: ShaView>`; through layers
`<L: LexView + ParseView>`). **`&dyn` is used only at a root, over the full trait**: a `&dyn ViewB`
cannot be passed on as a `&dyn ViewC` (unrelated traits; upcasting reaches only supertraits). This
corrects r2's "`&dyn Sha256` default", which contradicted KILN21 §2.5. A pure function such as
`sha256` gets a **monomorphic** contract with no type parameters of its own (O7, Q2).

**The VOS class K profile** (planned) generates `#![no_std]`, no-`alloc`, no-`dyn` interface and view
code (VOS01 SH1, SH4); `List` results become caller-supplied fixed-capacity buffers; doubles and
armory are dev-dependencies in their own packages, which SH12's closed allowlist must admit (§10).
`vos-sched-contract` and the other VOS contracts are class K (`vos.toml`) and need this profile; the
cutoff pilot (I14) is not class K.

### 3.6 Bridges (planned; O9)

A bridge is a generated implementation in lane A, backed by lane B over `wasm` or native FFI.

- The artefact is built by a lane-B **assembly**; the lane-A root consumes it through an **artefact
  edge** keyed on its digest (KILN21 §2.2 rule 2) and hands the loaded module to the bridge as an
  **injected capability handle** (loading it is host authority, rule 17).
- It passes the vectors and the **CWE suite** (§5.7) in lane A's runner against the rebuilt artefact.
  Boundary copies are where CWE-787, 125 and 190 occur, so the suite adds length, offset and size
  cases for every copy, which is listed in the bridge's metadata.
- **Today** the 45 wasm wrappers are candidates. The 24 `code/packages/mosaic/*` packages are
  **not** bridges: they are **test assemblies** whose tests link the Mosaic compilers (KILN21 §2.1,
  Q8; round 5, L-3).

## 4. Doubles and variation

### 4.1 The doubles (planned)

The doubles are generated per operation into `-contract-doubles`.

| Double | Behaviour |
|---|---|
| **Stub** | Two forms. `assume(input).returns(output)` is hypothetical and is not replayed. `expect_real(input).returns(output)` is a claim about the real implementation and is replayed (§6). Every scripted output is checked for **output legality**: type, legal codes and output-only promises. An `assume` script is **not** checked against input-to-output `ensures`, or it would lose its purpose (round 3, L-7). Open dimensions are varied. |
| **Spy** | Records the inputs, order and count of calls. |
| **Mock** | A stub with expectations on calls. |
| **Hostile** | Unscripted, contract-legal adversarial results: boundaries, every legal code, varied open dimensions, and results from the `model` where one exists. |
| **Conformance shim** | Wraps the real implementation at roots (§4.4). |

Protocol contracts (VER04m mode P) refuse calls made out of protocol order.

### 4.2 Schedules and budget (planned; round 3, M-5)

A test runs once per **schedule**; several doubles share **zipped** schedules. **Mandatory schedules** (reversed, rotated, wrong-key sorted, empty and singleton where legal, each
legal code once) are generated **per operation** and run only for tests whose calls return an open
dimension or more than one code; a test whose doubles have nothing open runs once. Then **`K` random
schedules**: 3 in pull requests, 32 in full builds. Time is virtual.

**The budget covers the random part only**: the smaller of 120 s and one baseline run per package,
and 20 CPU-minutes per pull request. Over budget, `K` falls to a floor of 1, stated in the plan;
over budget at `K = 1`, the build **reports, not fails**, and the package becomes a ratchet site.
**The cost is unmeasured** (about 7 runs per test in pull requests, 38 in full builds); measuring it
is **S3 work and an S4 entry criterion** (KILN21 §12.2; round 6, L-3), because of KILN21 O12.
Catch-up runs use `K = 3`.


### 4.3 Seeds (planned; round 3, M-4, L-10)

The seed is **injected** (a constructor parameter the harness root passes, rule 17) and equals
`H(V(C, K), test name, epoch)`: keyed on the caller's view, so an unrelated contract change reseeds
nobody. **The epoch is the ISO week of the base commit's committer date**, reproducible
from the base, with no commit. For a pull request the base is `merge-base(origin/main, head)`
(KILN21 §7.1); for a `main` catch-up run it is `HEAD`; bisection reuses the failing run's seed at
every revision (KILN21 §8.7; round 5, L-4). Every failure prints the seed, dimension, value and a
replay command.


### 4.4 The conformance shim (planned)

Roots' and test assemblies' **test targets** wire `Conforming<Impl>` (round 4, L-1). It checks each real result against the contract,
re-scrambles open dimensions and, in full builds, records the call (§6). It never ships, which a
lint in the style of **VOS01 SH16** enforces (round 3, L-8).

### 4.5 Doubles and bridges stay honest (planned)

Vectors run against every double and bridge; sabotaged doubles are negative controls.
**Output-space coverage**: outputs recorded at roots and in suites are classified by shape: length
class, code, empty, singleton, boundary and CWE-relevant extremes. The hostile generator must be able
to produce every class. A class it cannot produce blocks cutoff eligibility (KILN21 §4.5, E6).


### 4.6 What this does not make impossible

The claim is that **reliance on a declared-open dimension fails in the caller's own pull request**.

| Route left open | Layer | Status |
|---|---|---|
| Reliance no test observes | consumer vectors, the mutation gate, uncut builds | partly covered |
| A legal output no double produced | output-space coverage | planned |
| Performance; undeclared panics | `bound` claims (VER20); `rejects`, VER33 §4.8 | gaps unless declared |
| Dimensions outside the type system; Rust `Debug` text | variation by type; a lint | a gap; planned |
| Logs, files, environment | capability doubles; Spec 13 Layer 4; VER08a/b/c | partly covered |
| Reflection, `unsafe` | VER29 §8 | planned |

### 4.7 Flakiness policy (planned; round 3, M-4)

A seed-dependent failure is a reliance bug, never retried; within an epoch seeds are fixed. A failure
under a fresh epoch or full-build seed files a `reliance-bug` issue against the caller; it is not a
cutoff escape. It stops blocking unrelated pull requests only through an entry in the caller's
committed `reliance-quarantine.json`, added by a human pull request, naming the issue and **expiring
after 14 days** (renewable once). This **is** a quarantine with an expiry, named as one; the file's
size is ratcheted.

## 5. Implementations and the test armory

### 5.1 Binding

An implementation binds ports with today's vocabulary (VER04 §6; rung A0), may declare `realizes`
(VER33 §4.8), and has VOS02 kind `production`, `reference` or `any`.

### 5.2 The generated stub (planned)

`contract new-impl <contract> <lane>` emits bodies returning the reserved `Unimplemented` code; the
whole armory, CWE suite included, compiles and fails on day one.

### 5.3 The armory

| Kind | Generated from | Status |
|---|---|---|
| Unit tests and portable vectors | claims, examples, vector files | **today** for bound `op`s (VER04h, VER04i; `warrant-grammar` `evidence.rs`, `vectors.rs`); planned for ports |
| Property, fuzz, hostile-input and bounded-exhaustive tests | claims, input contracts | **today** (VER04h, VER05, VER06) |
| Solver cases; kernel proofs | claims; the model | planned (VER34; VER33 §5, §8) |
| **CWE suite** | the contract's shape (§5.7) | planned; precedents today (§5.7.1) |
| Integration tests | the shim | planned (§4.4, §5.6) |
| Mutation gate, CWE mutants included | the implementation | planned (§7) |
| Consumer vectors | `expect_real` scripts, recordings | planned (§6) |

### 5.4 The focus report (planned)

One `contract-focus/1` JSON per implementation and lane, plus a short human summary. **Failures
come first, grouped by operation and, for the CWE suite, by CWE id.** Unproven items follow, then
passing ones.

Per item: status and rung; which kinds of test failed; the smallest failing case with replay;
coverage holes; surviving mutants with their CWE id; output classes the hostile double cannot
produce; CWE classes marked not applicable, with their non-claim; and the count of callers with only
`assume` scripts.

### 5.5 Partial adoption

Nobody must adopt generated interfaces or proofs (VER33 D2); existing code binds at A0 and gets
every armory row that exists for `op`s today.

### 5.6 Test assemblies and grammar vectors

End-to-end tests run only in **test assemblies**. Each front end's tests become data: a
`.tokens`/`.grammar` source plus a serialised grammar defined by `grammar-tools-contract`.

**Grammar files today** (round 3, L-2): 102 `_grammar.rs` files under `code/packages/rust`; stage 3
of the lexer (KILN21 S5) makes `grammar-tools compile-tokens` emit constructor calls against the
contract and regenerates them all.


### 5.7 The CWE suite (planned; O11)

**The goal.** For every CWE class that the contract's shape admits, the generator emits tests.
Passing them is part of what makes an implementation **conforming**. This is a gate, not only a
report.

#### 5.7.1 What exists today

| Precedent | Where | What it shows |
|---|---|---|
| WX-H, CWE-789 | `warrant-grammar/tests/wxh_vulnerable.rs`; the fix in `tests/wxh_evidence.rs`; the observer in `tests/generated/wxh_evidence.rs` (about lines 920 to 988) (VER04j §6.7) | A **process-global `#[global_allocator]`** observer, with a supervisor and an observer timeout, installed by the generated evidence binary, not passed to the subject (round 4, H-4). A decompressor that sizes `Vec::with_capacity` from a header field "*observably fails* the generated evidence, and the capped fix passes" (a negative **and** a positive control), and the process survives a 4 GB request. This is the template for every observer and control below. |
| WX-G, CWE-193 | `warrant-grammar/src/evidence/inout.rs` (line 556) | A generated skip-last-write off-by-one subject |
| VER26, CWE-208 | `VER26-ct-compare-pilot.md` | A constant-time comparison pilot. CWE-208 is a computed, unapproved exemption. |
| CWE-674 | `parser/src/grammar_parser.rs` (lines 1945 and 2728) | Recursion hardening, by hand |
| Non-claims | `code/specs/schemas/ver13-non-claims-v1.schema.json` | Rows of `package`, `cwe` (an integer), `claim`, `source` and `statement`. Rule AC-12 of `ca-assurance-report --check` refuses a report that shows such a property as proved. |
| The catalogue | `code/scripts/assumption_catalogue.py` | It validates non-claim rows (`NON_CLAIM_FIELDS`, line 1161) and knows a `weakness-row` source. |
| Spec tags | prose in many specs | CWE-20, 22, 78, 94, 125, 190, 208, 362, 367, 369, 400, 407, 416, 502, 674, 787, 835, 843 and 1321 are cited, mostly as hand-written limits |

#### 5.7.2 Applicability is derived from the contract

The checker walks every operation's parameter and result types and emits one obligation per row
that matches. A hand-written list adds nothing; only a non-claim removes an obligation.

| Contract feature | CWE classes | Generated hostile inputs | What the test observes (through external observers, §5.7.3) |
|---|---|---|---|
| Any input of unbounded size (`Text`, `Bytes`, `List`) | 20, 400, 770, 789 | empty, maximum, maximum + 1, size bombs, a declared size larger than the data | `Limits` codes; the heap observer (§5.7.3) under the declared `bound`; no abort. The checker **refuses** such an input with no declared `bound` or `Limits` unless a non-claim covers it (round 4, M-12). |
| Recursive types and nesting | 674 | depth bombs at the limit and at limit + 1 | a depth code; the subject runs on a supervised worker with a fixed small stack, and an overflow is a failure |
| Loops over input; parsers | 835, 1333, 407 | adversarial repetition, regex-backtracking shapes, at sizes `n`, `2n` and `4n` | a **deterministic work counter** (§5.7.3): the growth ratio between sizes must fit the declared `bound`, and a counter budget stops non-termination; never a CPU or wall-clock deadline (round 5, M-7) |
| Integer parameters and results | 190, 191, 369 | 0, 1, −1, min, max, overflow pairs | the declared code or a checked result; never a wrapped value |
| Index, offset and length parameters | 125, 787, 193 | −1, `len`, `len + 1`, `start > end`, a last-element-only case | the code; no read or write outside the range (bridges: sanitizer builds) |
| Capability handles | 22 | `..`, absolute paths, symlinks into and out of scope, NUL, mixed separators | access stays inside the handle's scope: libraries against a simulated host; **host-service implementations** (the real `fs.read_file`) against a real filesystem sandbox (a temporary directory with real symlinks) in a test assembly (round 4, M-13) |
| Argv and command builders | 78, 88 | shell metacharacters, leading `-`, spaces, NUL | the argv vector is exact; no shell is spawned |
| Text sent to logs or terminals, marked by a `cap log.write` or `cap term.write` parameter | 117, 150 | control, bidi and escape characters (as in #22446) | the output is quoted and shortened |
| Format-like parameters | 134 | format verbs (`%n`, `{}`, `${}`) | the verbs appear literally |
| Errors | 209 | inputs that carry secrets or internal paths | error values carry codes and declared fields only (§2.4); no declared error field may be labelled `secret` or carry input text unless the contract says so; the catalog text holds no input |
| Values labelled `secret` (VER04 labels, **today**) | 208, 226, 316 | equal-length inputs differing early versus late | count- or trace-based evidence (equal instruction or branch traces, as VER26 uses), never wall-clock timing, which is a flake source; otherwise **unproven**; zeroisation where modelled |
| Decoders and deserialisers | 502 | typed garbage, type-confusion shapes | only declared shapes decode; no code path is selected by the data |
| Protocols and concurrency (VER04m mode P) | 362, 367 | interleaved check-then-use traces in virtual time | protocol order is refused (TOCTOU) |
| Dynamic keys (every TypeScript and JavaScript lane) | 1321 | `__proto__`, `constructor`, `prototype` | no prototype mutation |
| `Option` or nullable values | 476 | absent at every position | no null dereference; the declared code |

#### 5.7.3 Rules

- **It is a gate.** An implementation or bridge is conforming only when every applicable obligation
  **passes**; failed and unproven obligations both block, until fixed or covered by a non-claim.
- **Observers are external to the subject** (round 4, H-4). The test harness root installs them; an
  observer the subject must call or could bypass (a fuel meter it ticks itself; a subject that
  imports the observer's module, refused by a lint) makes the obligation **unproven**. CLAUDE.md rule
  17 governs library code, not the test root that installs an observer. Observers and simulated hosts
  are test infrastructure (KILN21 §2.1). Per lane (round 5, L-8):

| Lane | Heap (400, 770, 789) | Depth (674) | Work (835, 1333, 407) | Timing (208) |
|---|---|---|---|---|
| Rust | a `#[global_allocator]` in the generated harness (WX-H) | a supervised worker with a small fixed stack | LLVM `-C instrument-coverage` region counters | instruction or branch trace counts (VER26) |
| Go | a child capped by `RLIMIT_AS` or a cgroup memory limit, read as the cgroup's peak; `debug.SetMemoryLimit` is only a soft target | `debug.SetMaxStack` in the child | `-covermode=atomic` counters, read through `runtime/coverage` | unproven |
| TypeScript | a child capped the same way; `v8.getHeapStatistics` plus `process.memoryUsage()`'s `arrayBuffers` and `external`, since typed arrays live outside the V8 heap | `--stack-size` in the child | V8 precise coverage with call counts, through the inspector | unproven |
| Python | `tracemalloc`, started by the harness, in a child capped the same way | a supervised worker thread with a small stack and recursion limit | `sys.monitoring` branch and instruction events (3.12+) | unproven |
| Bridges (wasm) | linear-memory limits | the engine's stack limit | the engine's fuel | fuel counts |

- **Work is measured deterministically** (round 5, M-7). Each work obligation runs its hostile family
  at sizes `n`, `2n` and `4n` (`n` from the contract's `Limits`). The counters' growth ratio between
  consecutive sizes must not exceed the declared `bound`'s ratio by more than 25% (2 for O(n), 4 for
  O(n²)), so an O(n²) subject fails an O(n) bound without timing. Termination (835) is a counter
  budget of four times the subject's own count at `n`, extrapolated to `4n` by the declared bound
  (round 6, L-12), polled by the supervisor; exhausting it is a failure. The job's own timeout is
  only a backstop, and hitting it makes the obligation unproven, never passed.
- **Every observer has a builtin control** (round 6, M-12). Coverage counters and in-heap observers
  miss work and memory inside the runtime, so each lane adds negative-control fixtures that hide the
  fault there: a builtin search inside a loop (`Vec::contains`, `strings.Index`,
  `Array.prototype.includes`, `list.index`), `new Uint8Array(n)`, `make([]byte, n)`,
  `bytearray(n)`. An observer that cannot fail its control leaves the obligation **unproven in that
  lane**. CWE-1333 runs patterns through an engine with step counts or fuel (a wasm regex engine
  under fuel, `fancy-regex` with a backtrack limit), or is unproven per lane with a VER13 row. The
  Python lint also refuses a subject importing `tracemalloc`, `sys.monitoring`, `sys.settrace`, `gc`
  or `ctypes`.
- **Controls.** Each obligation has a **negative-control fixture**, a known-vulnerable subject that
  must fail (unbounded `with_capacity`, a missing depth check, `<=` for `<`, wrapping arithmetic, an
  unquoted log write, `..` passed through, a quadratic loop under an O(n) bound), and a **positive
  control**, a capped subject that must pass (round 4, L-7). If either misbehaves, the test is broken
  and the armory fails. Fixtures live in `-contract-armory`, used only by armory test targets; **no
  root may wire one** (a VOS01 SH16-style lint).
- **Reachability, per site** (round 5, M-8). Controls prove the oracle, not that the hostile inputs
  reach the real implementation. The lane's checker (the same pass as the use check: rustc MIR,
  `go/ssa`, the tsc API, Python `ast`) **enumerates the parameter-dependent sites** of each
  obligation: allocation sizes, index and slice expressions, recursive calls, and loop bounds whose
  operands depend on the obligation's parameter; allocation sites include every lane idiom whose
  size is an operand (`with_capacity`, `vec![0; n]`, `resize`, `repeat`, `new Array(n)`, `[0] * n`,
  `make`). Dependence is a minimal analysis: intraprocedural def-use, through the parameter's own
  record fields and direct calls inside the implementation package, with no alias analysis. The site
  set is **incomplete**, and the obligation unproven, if the path has an indirect call, `unsafe`, FFI
  or reflection, or a tainted value is stored where the pass does not track it (another object's
  field, the heap, a closure, a global, a collection); a call out of the package with a tainted
  argument is itself a site (round 6, M-13). **The witness is operand-based**: the harness records
  each site's operand, and some input of the obligation's attack family must reach every enumerated
  site with an operand at or beyond the declared limit (the cap, `len`, limit + 1), and kill every
  viable tagged mutant there. A site executed only with small operands, as behind a checksum the
  hostile inputs fail, is reported by name as unproven. A lane without this pass has no witness, so
  its obligations are unproven, never vacuously passed.
- **CWE tagging of mutants** is defined by operator and site: a mutant is tagged CWE-k when its
  operator is in k's set and its site is an enumerated site of a k obligation. The sets are:
  400/770/789, removing or widening the bound on an allocation size (`min(n, cap)` to `n`); 674,
  deleting a depth check or its increment; 125/787/193, `<` and `<=` swaps, `±1` and removed bounds
  checks at index sites; 190/191/369, checked to wrapping arithmetic and removed zero checks;
  835/1333/407, removing a loop exit, budget or memo check. `cargo-mutants` has no tags, so a
  generator adds these operators at enumerated sites and tags the lane tool's mutants by the same
  rule.
- **"Not applicable" must be justified.** A class that applies by construction can be dropped only
  by a VER13 non-claim row (`package`, `cwe`, `claim`, `source`, `statement`), committed beside the
  contract. AC-12 then refuses any report that shows the class as proved. A new non-claim is a
  weakening (§8).
- **Bridges** pass the same suite plus boundary-copy cases (§3.6). **The focus report** groups CWE
  results by id and lists uncovered sites (§5.4).

#### 5.7.4 What a pass does and does not establish

| A pass establishes | It does not establish |
|---|---|
| The generated hostile inputs were handled as the contract says, under an external observer, and reached **every** enumerated parameter-dependent site at or beyond its limit (the operand-based witness) | That the class is absent. Inputs are a finite sample; a different trigger may exist. |
| The test can catch the bug and does not over-reject: its negative and builtin controls failed and its positive control passed | That the observer sees everything. The global allocator does not see `mmap` or foreign heaps; coverage counters do not see work inside builtins or native regex engines, unless a builtin control shows they do. |
| The class was considered: either tested or recorded as a non-claim | Anything about the implementation's code that the contract does not reach: `unsafe` (VER29 §8), FFI (Miri and sanitizers), CWE-416 and CWE-843 |

**Out of scope** are logic and authorisation flaws the contract does not model (CWE-284, 285, 862
and 863), cryptographic strength (CWE-327), and side channels other than declared timing. CWE-94 is
in scope only when a contract declares an interpreter input.

## 6. Consumer-recorded vectors (planned)

Vectors live **in the consumer's package**. They are registered with the target and **copied** into
the target's `-contract-armory` by the generator (committed, under the regeneration check), so the
armory never reads the consumer's directory (round 4, L-2; KILN21 §2.2 rule 4). The copies count in
`S(K)` and replay against head implementations.

| Source | Replayed as |
|---|---|
| `expect_real` scripts | `input → output`, modulo open dimensions; never shrunk |
| Spies | inputs; results are checked against predicates |
| Shim recordings from roots | `input → real output`, modulo open dimensions |

`assume` scripts are not recorded. A cap of 1,000 vectors per (consumer, contract) **fails** when
exceeded; a drift check guards them. Each direction of drift is caught: doubles over-promising (vectors
against doubles), a false `expect_real` (replay), an unproduced legal output (output-space coverage).

## 7. The mutation gate (planned)

Mutants come from the pilot lane's tool (`cargo-mutants`, StrykerJS or a Go mutator; none is used
today) plus §5.7.3's tagged CWE operators. Only the contract suite counts: vectors, consumer
vectors, properties, CWE tests and fuzzing at a fixed budget. The gate is KILN21 §4.5's row E5: at
least **95%** of viable, non-equivalent mutants killed, **80%** per operation, **100% of CWE-tagged
mutants**, and reviewed equivalents capped at 5%. **Zero viable tagged mutants at an enumerated site
is unproven, not 100%**: the site then needs its coverage witness (§5.7.3) or a non-claim.
Precedents: VER04n §11's sabotage controls, and `vos-sched-contract/warrant/mutants/*.part`.

## 8. Contract-change governance (planned)

| Change | Requirement |
|---|---|
| Adding a vector, claim, promise or CWE obligation | ordinary review |
| **Any edit or deletion of an existing vector**, a weakened promise, a widened `rejects`, a removed or renumbered code, a **new CWE non-claim** | a weakening: VER29 §5.3.1's `contract_regression_gate` fails without `Contract-Change-Accepted: <contract id>: <reason>`; KILN21 §8.8's clock applies |
| A consumer's recorded vectors | only the consumer changes them (but see below) |
| Widening a root's grant | Spec 13 Layer 5 |

**When `P` legitimately changes an output `C` pins with `expect_real`** (round 3, M-6): **either**
three steps (`C` moves the script to `assume`, a weakening with the trailer; `P` changes; `C`
restores `expect_real` with the new output), **or** one pull request whose `Contract-Change-Accepted`
trailer names `C`'s vectors.

CODEOWNERS lines are Q3.

## 9. Retiring `required_capabilities.json` (if the owner confirms, Q1)

### 9.1 What the files hold

There are **4,395** files named exactly `required_capabilities.json` (4,311 in `code/packages`, 75 in
`code/programs`, 8 in `code/specs`, 1 in `code/tests`), plus 4 fixtures named
`*_required_capabilities.json`.

| Responsibility | Count |
|---|---|
| Host-authority grants | 1,327 grant objects and 325 string entries, in about 680 files (round 3 recounted 680 against my 681: reader noise, L-4) |
| No authority (empty lists, or only `false` flags) | 3,714 files |
| Toolchain and dependency facts | about 30 files |
| Lint exceptions (`banned_construct_exceptions`) | 8 files |
| Schema drift: 158 bare lists; 41 `required_capabilities`, 6 `abilities` and 1 `permissions` keys; 2 `sql-planner` flag-only files | 208 files |

### 9.2 Where each responsibility goes

| Responsibility | Destination |
|---|---|
| A library's authority | capability parameters (§2.2) |
| A root's authority, with its scopes | the root's grant list (a Warrant `assembly`; VOS02 profiles keep their manifest) |
| Role, toolchain and dependency facts | VOS02's `vos.toml` schema, extended with roles |
| Lint exceptions | analyzer configuration signed under Spec 13 Layer 3 |

During migration `ca-capability-analyzer`, `capability-cage-generator`,
`required-capabilities-compiler`, VER23a and Spec 13 Layer 4 read a **generated** JSON. **The
ratchet** counts files, entries and drift shapes, and each count only falls. The order is: R2
normalises; R3 deletes files that grant nothing (Q1); R4 moves facts; R6 moves grants.

## 10. Notes for other specifications (2026-12-22)

| Spec | Note |
|---|---|
| VER33 | §4.5 is unchanged. The `interface` profile admits capability handles, `port`, `view` and `uses`. |
| VER29 | §3.1's `code/specs/<package>.warrant` holds contract sources; **views do not live there** but in each caller's package, per lane (§3.3). Item references use `contract.<pkg>.item.<Item>`, distinct from claim ids. The §5.3.1 gate governs weakenings. KILN21 replaces §11's full rebuilds for contract-backed packages. |
| VOS02 | Its vocabulary and `vos.toml` are reused. Its hand-written contract crates are grandfathered. `reference` is confined to roots. |
| VOS01 | **SH1, SH4**: the class K profile generates `no_std`, no-alloc, no-`dyn` code (§3.5). **SH12**: the dev-dependency allowlist must admit `<name>-contract-doubles`, `<name>-contract-armory` and the doubles runtime. **SH15** is generalised as KILN21 rule 4. **SH16-style lints** keep the shim and negative-control fixtures out of roots. |
| KILN19 | The closed `Problem` enum becomes non-exhaustive, append-only codes, with today's values kept (§2.4). |
| VER13 | Non-claim rows are the only way to mark a CWE class not applicable (§5.7.3). |
| VER04j | WX-H is the template for CWE negative controls. |
| Spec 13 | If Q1 is confirmed, Layer 1's manifest is retired by ratchet. Default deny, Layer 3 and Layer 5 stay. |
| VER04, VER04z | VER04 §1's "later profiles" is answered by this spec. G4 is specified here and G6 is the pilot. VER04z §1's grant-manifest sentence is reversed only if Q1 is confirmed. |
| CLAUDE.md | Rules 17 and 19 name the JSON. If Q1 is confirmed, the owner amends them (R0). |

## 11. Slices

Each slice is about 100 to 400 lines, with tests and negative controls. **OR** marks a slice that
needs owner review.

| # | Slice | Depends on | OR |
|---|---|---|---|
| I1a | Grammar: `v2` with `profile interface`; `port` | — | yes |
| I1b | Grammar: `view`, numbered errors, `ordered`/`unordered` | I1a | yes |
| I1c | Grammar: `cap` parameters, `uses` with `item.` references | I1a | yes |
| I2a | Checker: the dimension rule, forbidden names, declared derives; refuses unbounded inputs without `bound` or `Limits` | I1b | |
| I2b | Checker: append-only codes; no path literals | I1b, I1c | |
| I3 | Go front end accepts the fixtures (G4) | I1c | |
| I4a | Go emitter into three packages (G5) | I2a | |
| I4b | Shape-rule negative controls | I4a | |
| I5 | Go per-operation doubles: stub, spy, mock | I4a | |
| I6 | Hostile double, per-field-path streams, schedules, base-week epoch, budget | I5 | |
| I7 | Vectors against doubles; sabotage controls; output classifier | I6 | |
| I8a/b/c | **SourceControl** (KILN21 S2a to S2c): mirror; move the logic; replace `simulated/` | I4a, I7, C3 | yes |
| I9a | Views: Go generation, pure bytes, `V` | I1c, I4a | |
| I9b | View enforcement: `go/types` use check including §3.3's conversions to `any`, with its negative controls | I9a | |
| I10 | Shim and recording | I6 | |
| I11 | `new-impl` stub; focus report with CWE grouping | I7 | |
| I12 | Consumer vectors; the three-step path | I5, I10 | |
| I13a | Rust emitter into three packages | I2a | |
| I13b | Rust shape rules and controls | I13a | |
| I13c | Rust views (generic bounds, UFCS) and doubles | I13a, I9a | |
| I13d | Rust use check (rustc driver) with §3.3's trait obligations; measure feasibility first | I13c | |
| I13e | VOS class K profile (`no_std`, no-alloc, no-`dyn`) | I13a | yes |
| I14 | **The cutoff pilot's contract generated** (KILN21 §12.1, S3): `typescript/logic-gates` (KILN21 decisions 12 and 13a). It needs every KILN21 §4.5 row, so it depends on the output classifier and the mutation gate; C4 gives it 209 and C5 gives 1321 (round 6, M-15) | I16a to I16d, I15, C3 to C6 | yes |
| I15 | Mutation gate for the pilot's lane (StrykerJS for TypeScript), with §5.7.3's CWE tags | the lane's doubles (I16b; I7 for Go), C3 | |
| I16a | TypeScript emitter into three packages: `.d.ts`, branded types, `ContractError` (§2.4), `exports` maps, shape-rule controls. Moved ahead of I13 by the pilot. | I2a | |
| I16b | TypeScript doubles, hostile double, schedules, vectors against doubles, output classifier: I5 to I7 for this lane, sharing only their lane-neutral generators, so not waiting for Go | I16a | |
| I16c | TypeScript views: `View<T, K>`, view factories, `V` from the shared behaviour descriptor | I1c, I16b | |
| I16d | TypeScript use check over the tsc API, with §3.3's rules and cast lint and their negative controls | I16c | |
| I17 | Python emitter, doubles and projections | I7 | |
| I18 | Bridge generator (TypeScript over wasm), artefact edge, CWE boundary cases | I13c, I16a, I16b, C4 | |
| I19 | Governance: trailer gate; the consumer-vector paths; new non-claims as weakenings | I2b | yes |
| **C1** | CWE applicability derivation (§5.7.2), non-claim check, unbounded-input refusal | I2a | yes |
| **C2** | External observers as test infrastructure, per §5.7.3's lane table: heap with child memory caps, depth, deterministic work counters and fuel, trace-count evidence, builtin controls; a real filesystem sandbox for host adapters | the lane's hostile double (I6; I16b) | |
| **C3** | CWE generators for size, depth, work (growth ratios), integer and index; negative and positive controls; per-site enumeration and witnesses; the SH16-style lint | C1, C2 | |
| **C4** | CWE generators for paths (22), argv (78, 88), logs (117, 150), format (134), errors (209) | C3 | |
| **C5** | CWE generators for secrets (208, 226, 316), decoders (502), protocols (362, 367), keys (1321), `Option` (476) | C3 | |
| **C6** | CWE mutants in the gate; focus report grouping | C3, I15 | |
| R0 | CLAUDE.md amendment, if Q1 is confirmed | Q1 | yes |
| R1 to R6 | Survey, normalise, delete (if Q1), move facts, capability contracts, move grants | R1 | R3, R6 |

## 12. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Retire `required_capabilities.json`?** It reverses VER04z §1, needs rules 17 and 19 amended, and deletes 3,714 files that grant nothing. | Yes, by ratchet. Delete only after the analyzer treats an absent file as empty. |
| Q2 | **Exemptions.** Does test infrastructure exist under O7? May `sha256` hold a dual role (182: 108 dev and 74 normal dependents; round 4)? Is a view parameter on every call chain to a pure function acceptable? | Yes to all three; measure at I14 (KILN21 Q1). |
| Q3 | **CODEOWNERS** for `ci.yml`, the build tool, vectors and roles? | Yes for `ci.yml`, the build tool and roles. Vectors and non-claims go through the trailer gate. |
| Q4 | **Claim wording.** | **Answered:** "cannot break any test above it". |
| Q5 | **Parameters.** `K` = 3 / 32; a budget on the random part only; 95 / 80 / 100% mutation kill; 1,000 consumer vectors; 14-day quarantine entries; CWE size and depth limits taken from each contract's `Limits`; work growth ratios at `n`, `2n`, `4n` with 25% slack and a counter budget of 4 times the subject's count at `n`, extrapolated to `4n`. | Accept, and revisit with the measured multiplier (§4.2). |
| Q6 | **Deploy gating.** | **Decided for the pilot** (KILN21 decision 13d, §8.9). |
| Q7 | **CWE scope.** Are §5.7.2's derived classes the right floor? Should any class be mandatory regardless of shape, for example 209 for every error? | Accept the derived floor. Add 209 for every operation with errors (already derived). |

## 13. Non-claims

Variation makes reliance visible; it does not make Hyrum's law impossible. Doubles and bridges are
only as honest as the contract. A passing CWE suite shows the generated cases were handled and each
test can catch its bug, not that the class is absent (§5.7.4). An obligation without an external
observer, or without a witness at every enumerated site, is unproven, never passed. A green armory
is `tested` (VER31 rung 1) unless a lifter raises it.

## 14. Review response

Rounds 1 to 5 are mapped in r4's and r5's §14 (`ac170f1c188`, `ee348ebed7b`); their answers stand
except where round 6 refined them. **Round 6** (on r5; KILN21 §14 maps the rest):

| Finding | Where answered |
|---|---|
| M-12 observer blind spots (builtins, typed arrays, soft Go limit, Python self-disabling) | §5.7.3: child memory caps, `arrayBuffers` and `external`, builtin controls per observer, 1333 through a fuelled engine or a non-claim, the wider Python lint; §5.7.4; C2 |
| M-13 executed is not exploited; aliasing; calls out | §5.7.3: the operand-based witness, untracked stores make the set incomplete, out-of-package calls are sites, allocation idioms; §5.7.4 |
| M-14 Go generics and map keys; static TypeScript projections | §3.3: Go instantiations, map keys and `==`; `View<T, K>` and the Python origin rule; controls (KILN21 §3.4) |
| M-15 the TypeScript lane | §2.4 `ContractError` and assertions on codes; §3.3 the use check over tests, the cast and deep-import lint, `exports` maps; §11 I16a to I16d, I14 with C4 and C5; KILN21 §2.2 rule 2 for chain-installs |
| L-1; L-2; L-3; L-11; L-12 | status and §0.1; §8 (KILN21 §8.8); §4.2; §3.3 Rust row; §5.7.3 termination budget |

## 15. Change record

- **r1** (`b3d2b24ccfb`) to **r5** (`ee348ebed7b`): see r5's §15.
- **r6** (this revision): the TypeScript error mapping and cast lint; Go generics and map keys, and
  `View<T, K>` types, in the type-obligation analysis; field-blind Rust traits; child memory caps,
  builtin controls and a fuelled 1333 in the observers; the operand-based witness; termination
  calibrated on the subject; I16 split into four slices; the pilot decided.

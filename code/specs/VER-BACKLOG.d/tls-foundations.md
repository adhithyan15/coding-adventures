# TLS foundations backlog

This shard tracks a repository-owned, auditable TLS 1.3 implementation path
across the repository's 18 language lanes. Its 18 `TLS-Fxx` rows below are
protocol milestones, not language lanes. This is a planning and gap record,
not an implementation or an assurance claim.
The existing [`tls-platform`](../tls-platform.md) contract deliberately delegates
cryptography and certificate verification to operating-system providers; this
backlog describes a separate, future Rust implementation that could eventually
sit behind a transport seam. It does not change that platform contract or
authorize production use.

## Protocol and evidence policy

Use [RFC 9846](https://www.rfc-editor.org/rfc/rfc9846.html) as the current TLS
1.3 specification baseline; it obsoletes
[RFC 8446](https://www.rfc-editor.org/rfc/rfc8446.html). Record the exact
edition and relevant sections in each future spec and fixture manifest. RFC
8446 may be cited for historical context or when an RFC
9846 section explicitly references it, but must not silently remain the
normative baseline. Every future profile/spec must include an RFC 9846 §9
compliance table. In the absence of a published application profile that says
otherwise, §9.1 requires `TLS_AES_128_GCM_SHA256`, signature support for
`rsa_pkcs1_sha256` (certificates), `rsa_pss_rsae_sha256` (CertificateVerify
and certificates), and `ecdsa_secp256r1_sha256`, and `secp256r1` key exchange;
it recommends `TLS_AES_256_GCM_SHA384`, `TLS_CHACHA20_POLY1305_SHA256`, and
X25519. Section 9.2 requires support for `supported_versions`, `cookie`,
`signature_algorithms`, `signature_algorithms_cert`, `supported_groups`,
`key_share`, and `server_name`, with conditional send/use requirements for
the applicable features. Deviations from §9 SHOULD recommendations require a
written profile rationale and review. The initial no-PSK pilot below is
deliberately a bounded profile and does not claim a generally TLS-compliant
endpoint. Queue a
server and full declared-profile milestone before any endpoint/compliance
claim; document any application-profile exception rather than silently
omitting an RFC §9 requirement.

Keep [RFC 8448](https://www.rfc-editor.org/rfc/rfc8448.html) example traces as
**illustrative examples with provenance**:
record the RFC section, example/flight, source bytes or exact transcription,
any transformations, and the expected comparison. They are useful for checking
that a stated handshake example still parses and for teaching/debugging. They
are not normative requirements, a complete conformance corpus, or a substitute
for independently specified expected results. Label every 8448-derived fixture
as such; distinguish it from vectors generated from normative algorithms and
from independent implementation/interoperability evidence.

No lane may claim constant-time behavior from source inspection alone. Each
cryptographic implementation needs an explicit leakage/threat boundary, review
of compiler and target assumptions, and a concrete validation plan. A passing
fixture proves only the fixture's bounded case. Keep unsupported algorithms,
extensions, groups, certificate forms, and platform behaviors explicit and
fail closed. Do not imply complete TLS 1.3 support until the applicable
conformance and interoperability scope is enumerated and met.

## Milestone contract and status

Each `TLS-Fxx` milestone is a bounded body of work, not a promise that the
entire protocol is implementable in one change. A row that spans distinct
specification, corpus, primitive, and composition changes must be split into
separate row-sized PRs, with the milestone row retained as the parent/receipt
index. `Proposed` means this shard makes no assurance claim. Reconcile actual
packages, evidence, fetched `origin/main`, and open PRs before choosing work.
Every implementation PR's definition of done (DoD) means:

1. a normative, version-pinned spec states input/output bounds, validation,
   errors, security boundary, and non-goals;
2. a machine-readable fixture corpus has provenance per case, valid and invalid
   controls, and an independent oracle or derivation; fixture runner behavior
   is deterministic and fails closed;
3. local tests cover boundary values, malformed encodings, and regression
   cases, and CI runs the canonical corpus; reported test evidence names the
   exact revision and commands;
4. security review addresses secret lifetime, zeroization where applicable,
   timing/leakage assumptions, parser/resource bounds, and unsafe/FFI boundary;
5. remaining unsupported behavior and evidence limits are recorded. No
   conformance claim exceeds the checked corpus and target matrix.

## Language-lane evidence rollout

VER04i defines the lanes as `rust`, `python`, `typescript`, `go`, `ruby`, `c`,
`cpp`, `java`, `kotlin`, `csharp`, `fsharp`, `elixir`, `lua`, `perl`,
`haskell`, `swift`, `dart`, and `ocaml`. These are 18 independent evidence
consumers. The initial implementation/protocol pilot remains Rust-only; every
other lane is a rollout item, not an inferred port. Use VER30's single canonical
corpus/generator and lane-specific runners/manifests rather than maintaining 18
independent fixture generators.

| Rollout stage | Per-lane acceptance and honest label |
|---|---|
| A. Portable, required before lane promotion | The real exported TLS primitive/component is called through its lane binding against the canonical corpus; include canonical finite cases, malformed/negative controls, and sabotage proving the runner detects a wrong result. Re-derive expected outputs with an independent oracle outside the implementation under test. Write manifests from the actual run and verify them with the canonical report/check path. This proves only the enumerated behavior. |
| B. Native, after A | Run that lane's PBT/fuzz engines against the same model and canonical `pbt-v1`/`fuzz-v1` controls where those engines are available. Record seeds, bounds and manifests. This is sampled evidence, not exhaustiveness. |
| C. Proof, only when toolchain supports it | Use the real lane source-to-WIR lowering and WIR proof pipeline. Never hand-author or copy labels. Until a claim has the corresponding generated certificate, retain the actual non-Rust `unchecked` label. Do not call a sampled or finite corpus run `bounded(N)`; VER31 reserves `bounded(N)` for a checked certificate over every input through N. `exhaustive` requires the full finite domain and the qualifying report fields, and is currently unreachable through the canonical report gate. Use `proved`, `proved-to-isa`, or `proved-to-gate-level` only when the VER31 gate validates the exact certificate/evidence chain and required assumptions. VER04i currently says non-Rust proof labels are unchecked. |

The 18-lane rollout order is Rust pilot, then one portable lane at a time using
the VER04i conformance kit, then that lane's native rung, then proof only when
its WIR frontend exists. F02's Python stdlib oracle replay is distinct from its
Python public encoder implementation port; only the latter can count as a
Python portable-lane API check. Track lane states as `not inventoried`,
`planned`, `portable`, `native`, or `proof` with linked receipts, never as a
TLS-support boolean. Initial inventory: Rust has existing implementation
packages but requires evidence reconciliation; the other 17 lanes are
`not inventoried` for TLS support until their real package/API and evidence are
checked.

## Existing Rust inventory and platform assumptions

Fetched `origin/main` already contains many narrowly scoped `tls13-*` Rust
packages, including `tls13-hkdf-label`, record/inner-plaintext/nonce and record
protection, key schedule, handshake/message components, X25519, AES-GCM,
ChaCha20-Poly1305, and a no-PSK server-flight path. This inventory is a
discovery aid, not an acceptance receipt. The initial F17a client composition
remains queued; the existing server-flight package is not itself an end-to-end
handshake receipt. Before changing any milestone, map
existing package specs, fixture corpora, tests, open PRs, and their limits into
the row; preserve independent package boundaries and do not rewrite existing
APIs to fit this roadmap. In particular, F01 closes specification/corpus/
independent-evidence gaps around the existing encoder; it does not add another
encoder, a decoder, or a public API.

The fetched Rust inventory recognizes `secp256r1` in
[`tls13-named-group-policy`](../../packages/rust/tls13-named-group-policy/), but
that package supplies group and length metadata. The
[`tls13-key-share`](../../packages/rust/tls13-key-share/) package frames and
checks offered group entries; it does not decode P-256 points or perform key
agreement. The repository-owned
[`tls13-x25519-key-agreement`](../../packages/rust/tls13-x25519-key-agreement/)
executes X25519, whose existing 5-by-51-bit field code is for
`2^255-19`. It is a different modulus and representation from P-256's
`2^256-2^224+2^192+2^96-1`; do not treat it as a generic prime-field
implementation. The repository now has a [P-256 coordinate-field arithmetic crate](../../packages/rust/tls-p256-field/) for canonical field conversion and modular add/subtract/multiply. It is not a point, scalar, curve-validation, or ECDH API. The P-256 test bytes in key-share framing tests do not establish point validation or ECDH behavior.

The current `tls-platform.md` describes Schannel on Windows 11/Server 2022,
Network.framework on macOS, and OpenSSL FFI on Linux. These are design-level
provider baselines only: supported macOS/Linux release minima and exact
provider versions, exact compiler/toolchain versions,
OpenSSL version/configuration, CPU/ISA assumptions, timing properties, root
store behavior, clock policy, and CI target matrix remain to be pinned by
evidence before any platform claim. The Rust in-memory pilot does not inherit
these provider claims.

## Composition gates and run-loop receipts

VER04i controls finite evidence and labels per lane; do not turn a corpus pass
into a timing or universal proof claim. VER29 applies only when one component
assumes another component's published claim: pin the lower manifest/claim and
digest, check exact operation coverage and failure paths, and keep unresolved
links visible. VER30 supplies the per-language rollout and inventory discipline;
do not create a parallel TLS evidence registry. VER31 is the release-tier
computation and release gate: a TLS release needs its computed report, declared
assumptions, exact reviewed bytes and all applicable floors. No publishing is
authorized here, and VER00 §12.1 still blocks approval machinery. VER33's ADL
algorithm profile remains a draft pending approval; do not treat its proof
requirements as live before that approval.

For each row-sized PR and after each merge, follow the central [VER delivery
and prioritization run loop](../VER-BACKLOG.md#delivery-and-prioritization):
reconcile fetched `origin/main` and open PRs; update this row with the merged
commit, exact commands/CI run or evidence receipt, what it does not establish,
and the next dependency. Preserve failed runs and unresolved assumptions; do
not replace them with a successful retry without recording both.

| Milestone | Bounded work | Prerequisites | Definition of done / evidence boundary | Status |
|---|---|---|---|---|
| TLS-F01 | Specify and evidence the existing Rust `tls13-hkdf-label` public encoding | Repository contains `code/packages/rust/tls13-hkdf-label`; reconcile the current API/implementation and RFC 9846 before scoping. This parent indexes two row-sized children; neither adds a decoder or replacement encoder. | Specify and fixture only the public `HkdfLabel` encoding. Labels are 1..=249 opaque bytes; context is 0..=255 bytes. Any u16 output length is valid for framing; distinguish its wire field from HKDF-Expand limit (`255 * HashLen`). Exact bytes, boundaries, error precedence, no-mutation controls, and independent derivation are required. Expansion/output-secret cases belong to F08/F12; no decode/round-trip requirement. | Complete; F01a and F01b merged |
| TLS-F01a | Normative spec for Rust `HkdfLabel` public encoding | TLS-F01 parent; existing Rust API and RFC 9846 §7.1 reconciliation. | Add [the encoding contract](../tls-hkdf-label-encoding.md) for exact wire bytes, limits, validation/error precedence, capacity and mutation behavior, public surface, mathematical model, and evidence boundaries. Docs only: no corpus, tests, proof, or tool-support claim. | Merged as PR #20271; exact merge and gates recorded below |
| TLS-F01b | Canonical corpus and independent evidence for Rust encoder | Merged TLS-F01a contract. Portable Warrant `inout` adapter evidence is not available until existing CV2-S12 lands; this finite corpus does not depend on that tooling work. | Add one package-local versioned JSON corpus, independently derive expected bytes with a standard-library Python oracle, and replay the same records through the existing Rust public API. Include boundaries, constructor error precedence, buffer atomicity/tail preservation, and field-specific mutation controls. This finite corpus establishes only its listed cases. Warrant adapter work remains owned by CV2-S12; no duplicate Warrant request, decoder, API change, or proof claim. | Merged as PR #20275; exact merge and gates recorded below |
| TLS-F02 | Second-lane API replay and portable fixture provenance | F01 corpus; Rust API and one additional public language API are needed. | Replay the corpus through the existing Rust public encoder and an actual second-lane public implementation (start with a Python public encoder port); compare both against independently derived expected bytes. Python stdlib may separately replay/reference-check expected fixture records, but label that as oracle/reference replay, not TLS lane implementation evidence. Verify corpus digest/version and stable bounded diagnostics. This proves only the two APIs and cases exercised, not general cross-language TLS parity. | Merged as PR #20280; exact merge and gates recorded below |
| TLS-F03 | Fixed-width integer and carry/borrow arithmetic | None; foundational math contract before field/curve code. | Split into specification/evidence and later implementation children. No general arbitrary-precision API or claim about compiler-generated machine code. | In progress: F03a spec; F03b corpus/oracle; F03c implementation |
| TLS-F03a | Normative fixed-width limb add-with-carry and subtract-with-borrow spec | F03; mathematical contract before field/curve work. | Add [the fixed-width limb arithmetic contract](../tls-fixed-width-limb-arithmetic.md) for `B = 2^w`, exact single-limb equations, little-endian chaining, range invariants, oracle and negative-control targets, neighboring package boundaries, and separate timing assumptions. Docs only; no fixtures, tests, implementation, generated proof, or timing claim. | Merged as PR #20284; exact merge and gates recorded below |
| TLS-F03b | Finite evidence corpus and independent integer oracle | Merged F03a spec; no candidate API required for oracle validation. | Validate the independent arbitrary-integer oracle and pinned edge vectors before implementation exists using the [F03b fixture and checker](../data/tls-fixed-width-limb-arithmetic/README.md). Define deterministic 4/8-bit enumeration (512 additions and 512 subtractions at 4-bit; 131,072 of each at 8-bit) using compact domain/generator receipts rather than a required per-case dump; record provenance, exact counts, and oracle-checker negative controls. Add boundary-rich seeded 32/64-bit samples and multi-limb reconstruction. No candidate replay or proof claim; CI integration is staged with F03c. | Merged as PR #20288; exact merge and gates recorded below |
| TLS-F03c | Initial Rust fixed-width limb add/sub candidate | Merged F03a/F03b; Rust width/intermediate contract and exact external corpus binding. | Implement the small public API in [the Rust package spec](../tls-fixed-width-limb-arithmetic-rust.md) at 4/8/32/64 bits with typed carry/borrow bits and checked operand bounds. Package BUILD checks the F03b oracle, then the actual public exports replay the pinned 4/8-bit exhaustive and 32/64-bit sampled receipts plus edge/chain vectors. Add candidate-output mutation controls and state the non-constant-time boundary. No field arithmetic or proof claim. | Merged as PR #20337; exact merge and gates recorded below |
| TLS-F03d | Fixed-width limb model and source proof work | F03c candidate and stable API; proof toolchain and explicit boundary between finite model evidence and source linkage. | Split the direct finite bit-vector miter from any source-to-model work. F03d1 checks only widened equations against serial recurrences at named fixed widths. F03d2 remains blocked until the supported Rust/WIR type/construct scope and symbolic operations are addressed; no backend widening or candidate-source changes are hidden in F03d1. | F03d1 merged; F03d2 blocked |
| TLS-F03d1 | Finite model-only carry/borrow miter certificates | F03a equations, F03b independent oracle and F03c fixed-width candidate contract; existing bit-blaster, CDCL and DRAT checker. | For each completed width, compare widened `w+1`-bit add/sub equations to separate bit-serial recurrences over all `2^(2w+1)` symbolic input assignments. Require UNSAT and kernel acceptance of DRAT against the exact CNF, plus SAT decoded witnesses for result/flag mutants checked by a separate integer oracle. Record width/domain and CNF/DRAT digests. No A2/PIF, VER31 rung, source proof, timing claim, or public API behavior claim. See [model miter scope](../tls-fixed-width-limb-arithmetic-model-proof.md). | Merged as PR #20372; exact merge and gates recorded below |
| TLS-F03d2 | Rust source-to-model linkage for limb arithmetic | F03c candidate; scoped source subset and symbolic WIR prerequisites must be resolved first. | Current candidate uses `u128` intermediates, custom `Result`/enum and result structs, and `%`; VER25a/VER25b cannot lower that surface, and WIR symbolic execution rejects remainder. Decide a source-compatible proof shim or separately specify backend extensions, then provide checked source/WIR correspondence. No A3 or code-linked claim before those prerequisites land. | Blocked on source/WIR scope decision |
| TLS-F03e | Fixed-width wide multiplication and multiply-accumulate | F03a limb bounds and an explicit distinction between the one-bit add/sub flags and full-limb multiply carry. | Deliver the mathematical contract, an independent finite evidence corpus, and the narrow Rust candidate as separate children. Limit the arithmetic to one unsigned limb product or one product plus one addend and one full-limb incoming carry. Do not include multi-product accumulation or field algorithms. | In progress: F03e1/F03e2 merged; F03e3 Rust candidate; F03e4 deferred |
| TLS-F03e1 | Normative single-limb wide multiply and multiply-accumulate contract | Merged F03a fixed-width limb bounds. | Add [the TLS-F03e contract](../tls-fixed-width-limb-multiply.md) for 4/8/32/64-bit unsigned limbs, exact `(lo, hi)` product and `(lo, carry_out)` multiply-accumulate equations, full-limb incoming/outgoing carry, `B^2-1` maximum, representable `u128` bound at 64 bits, and explicit field/multi-product/timing exclusions. Docs only; no candidate, fixtures, evidence, or proof claim. | Merged as PR #20380; exact merge and gates recorded below |
| TLS-F03e2 | Independent multiply oracle and bounded evidence corpus | Merged F03e1; independent integer oracle and fixture conventions from F03b. | Exhaust all 256 4-bit products and all 65,536 4-bit multiply-accumulate tuples; exhaust all 65,536 8-bit products. For 8-bit MAC, include the 256 tuples from the four-field Cartesian edge set `{0, 1, B-2, B-1}` plus 4,096 seeded deterministic tuples. For each of 32/64-bit product and MAC, include 256 boundary-rich and 4,096 seeded deterministic samples, with recorded counts and seeds. A direct arbitrary-precision oracle must derive outputs; compare every generated case with a differently expressed checker such as shift/add or schoolbook multiply that does not use direct multiplication. Pin exact counts and separate input/output digests, encode all arithmetic values as canonical decimal strings for lossless portability above `2^53-1`, validate below-zero and at/above-`B` values separately for each argument label where the source representation supports them, and include swapped-low/high, omitted-addend, and carry-truncation controls. Oracle validation only; no candidate replay or proof claim. | Merged as PR #20385; exact merge and gates recorded below |
| TLS-F03e3 | Rust single-limb wide multiply and multiply-accumulate candidate | Merged F03e1 contract and F03e2 independent corpus; existing `tls-limb-arithmetic` API conventions. | Add only the two specified public operations for 4/8/32/64 bits with width validation and exact full-limb outputs. Replay the same pinned cases against the independent oracle and mutation controls. State the actual intermediate bounds and non-constant-time boundary. No multi-product API, prime-field operation, source proof, or timing claim. | Merged as PR #20394; exact squash and check receipts below |
| TLS-F03e4 | Feasibility study for scoped multiply/MAC model evidence | F03e1 mathematical contract; F03e3 candidate may inform source-shape inspection but is not required to establish finite candidate evidence. | Compare two independently expressed models, then measure tractable finite certificate domains or structural decompositions before committing to a certificate scope. Record measured CNF/solver/checker costs and an explicit stop/continue decision. State source/WIR linkage and timing boundaries; do not promise exhaustive wide miters before feasibility is measured. This is deferred and is not a gate for F03e3's finite candidate evidence or F04 planning. | Deferred; feasibility study only |
| TLS-F04 | P-256 prime-field arithmetic for `secp256r1` | TLS-F03c for the eventual multi-limb add/subtract candidate; TLS-F03e3 for product/reduction work. The field is fixed to the P-256 prime and a canonical four-`u64` limb adapter. | Prioritize F04a spec, then F04b independent oracle, then F04c Rust candidate for canonical elements and modular add/subtract. Only after those, do separate spec/corpus/candidate children for modular multiplication/reduction. F04g specifies P-256 field squaring and nonzero inversion as a mathematical contract; F04h is the separate independent oracle and F04i candidate sequence. Does not imply point validity, curve correctness, ECDH, timing properties, or TLS endpoint compliance. Only product/reduction depends on F03e3. | F04a (#20457), F04b (#20478), F04c (#20480), F04d (#20490), F04e (#20496), and F04f (#20507) are merged; F04f1 direct-wrapper hardening merged as PR #20517, squash `ca161e69fd953499d4a6db966ea479769d9ec186`, tree `bfed2474180fd5d5bd7999b47dff7ec040adfa40`; F04g merged as PR #20588: reviewed head `a41b5478c3bec0a87af69d447cea7b69e5838838`, authoritative squash `165cfe672885cee0d0dca9d0efb9ea6616d86846`, parent `1de2e1af4c5ce8724db7e0daa91f13b3482f8352`, verified tree `12461e9afe7069e0019bbc0ca3c50d93294109ae`
| TLS-F04a | Normative P-256 field-element representation and modular add/subtract spec | NIST SP 800-186 §3.2.1.3; RFC 9846 §§4.3.8.2 and 9.1 for TLS group and coordinate-encoding context; F03a limb equations. | Add [the P-256 field contract](../tls-p256-field-add-sub.md): field values `[0,p)`, four little-endian `u64` limbs as an abstract adapter, strict exactly-32-byte big-endian field-integer conversion, and canonical modular add/subtract. State carry/borrow reconstruction, error categories and precedence, oracle/corpus plan, security boundary, and non-goals. Docs only; no fixtures, tests, implementation, generated proof, or timing claim. F03e3 is not a dependency. | Merged PR #20457: reviewed head `63babf5f48661bfbd6da728481b636e2ed7cf5c2`, squash `6e228ee4706192290d702740cbac15bd58baa746`, tree `c75ee37ed37c20bb57ab412858146a252f369341`; CI run `46317146545` job `141561308595` and Books run `46317146433` job `141559679638` passed |
| TLS-F04b | Independent P-256 add/subtract oracle and bounded corpus | Exact merged F04a squash `6e228ee4706192290d702740cbac15bd58baa746`; no Rust candidate dependency. | Validate the standard-library arbitrary-precision oracle before a candidate exists. Pin canonical 32-byte-hex cases, edge/limb/modulus boundaries, codec rejects, 4,096 deterministic SHA-256 counter samples, exact generator/count/digests, reconstruction checks, and oracle-specific negative controls. Oracle-only scope: no candidate replay, API, implementation, proof, or timing claim; sampled cases are not exhaustive. | Merged PR #20478: reviewed head `f42a22a8202d515d4add0b04bff23bb9f0cace55`, squash `e5bb71ad632adf77b99e4e7e2d6db90763ebabac`, tree `e6eaa459f2b2b77912b55c1ca14e0b4c465f8dcd`; CI run `46345704577` job `141621721054` and Books run `46345704479` job `141620073062` passed. Corpus SHA-256 `a169f8d92c6eccf8262813ce123adbf9eb62775b5c123d13f8b2ac77029c482c`; 169 boundary memberships/op, 153 distinct pairs and output rows/op, 4,096 sample pairs/output rows/op, 12 codec rows, 8 oracle mutants, 4 fixture-tamper rejects, 2 input-guard rejects. |
| TLS-F04c | Rust P-256 canonical field conversion and modular add/subtract candidate | Merged F04a/F04b and F03c; the selected field representation remains P-256-specific. | Add only exact 32-byte big-endian field conversion and canonical add/subtract over the four-limb adapter, then replay the same corpus through public exports with candidate-output mutation controls. Preserve `wrong_length`/`noncanonical_field_integer` distinctions and canonical outputs. No multiply/reduce, scalar or point operations, constant-time, or curve claim. | Merged PR #20480: reviewed head `69b870ae81f5d9849710c8b8740267a5e0a29e35`, squash `63bde9d9c41f736980a61bf210e2eb1bf6dd442d`, tree `a53e3452eb97104e0a66bc3c9990aff591b329fb`; CI run `46352121099` job `141668681075` and Books run `46352121035` job `141632452246` passed; Linux, Windows, and macOS passed |
| TLS-F04d | Normative P-256 modular multiply/reduction contract | Merged F04a canonical representation; F03e1 full-limb MAC equation. F03e3 is the selected later candidate arithmetic basis, not a mathematical prerequisite for this spec. | Add [the P-256 multiplication contract](../tls-p256-field-mul.md): canonical `mul_p(a,b)=(a*b) mod p`, 16 schoolbook MAC cells into an eight-limb product, exact row-prefix invariants and fresh final carry cells, then a 512-bit canonical remainder reference recurrence with a 257-bit intermediate bound. Define canonical output, F04e independent-oracle targets and reachable mutation controls. No raw product/reducer API, optimized algorithm, square, inverse, point arithmetic, timing claim, or generic field framework. Spec only. | Merged PR #20490: reviewed head `b80a2e2b19dd646351d91ba7c7381ced294d4c05`, squash `3b3d998d1d7e6e3c5e2969dfbac642415985a297`, tree `5413e0353a05588307daa7f117cc4d75e2314a58`; CI run `46370940398` job `141695586659` and Books run `46370940164` job `141690189987` passed |
| TLS-F04e | Independent P-256 multiply/reduction oracle and bounded corpus | Merged F04d mathematical contract and merged F04b canonical-value/fixture conventions. | Independently derive and cross-check multiplication/reduction with arbitrary-precision `divmod` and a separate double-and-add checker. Pin 153 distinct boundary pairs (169 family memberships), 4,096 deterministic counter samples, three anchors, five mutation witnesses, exact input/output digests, and independent fixture-size/SHA guards. No candidate replay, exhaustive claim, or proof claim. | Merged PR #20496: reviewed head `65f8da4ecf39deacda076de6b52b84c5e6e8acfa`, squash `d9cbb93b31e59aa9850599e8b50b09f6aba155e9`, tree `27e8ec89acb30bfc6c87b392a31936cb2db6e950`; CI run `46376180875` job `141789551329` and Books run `46376180792` job `141730833282` passed. `python3 code/specs/data/tls-p256-field-mul/oracle.py --check` passes; 153 boundary pairs (169 family memberships), 4,096 sample pairs, 3 anchors and 5 oracle mutants. Unchanged 6,409-byte fixture SHA-256 `a30c8dd2578e6e0d50ac260d3d7f650a202777efe4e1e7823894af844990a8ee`; raw same-size SHA-tamper and 16,385-byte limit controls reject; oracle only |
| TLS-F04f | Rust P-256 modular multiply/reduction candidate | Merged F04d mathematical contract, merged F04c field API, F03c/F03e3 arithmetic helpers, and merged F04e oracle. | Add only canonical multiplication/reduction with a private schoolbook product and fixed 512-bit remainder reference. Replay exact F04e outputs through the public API and detect candidate-specific reduction mutations. No raw reducer API, square/inverse, point validation, ECDH, source proof, constant-time, or TLS conformance claim. | Merged PR #20507: reviewed head `61c32f8e9150741966462755f7f1af313af12a21`, squash `1e842213a9b180ecfc2ca152e836dcbd8da15c7b`, tree `b051d4e3f01786d113d977e35e36aeef7acd40a3`; CI run `46412791717` gate `141865867981` and Books run `46412791470` gate `141835022853` passed, including Windows `141833942337`, macOS `141833942363`, Ubuntu `141833942386`, and both Kiln jobs. Candidate source commit `3b7762eb5e5b71ad67797994ecbafb6afcbda509`; source/tests/corpus preserve the F04f delta. Full Unix package BUILD passed: F04b/F04e oracle checks, Rust tests (6/6), Clippy, rustdoc, and Tarpaulin 100% (107/107). Focused Go selector/cache tests passed. Validation-enabled scoped Go planner receipt: 1,560 packages discovered; four would-build packages (`rust/sha256`, `rust/tls-limb-arithmetic`, `rust/tls-p256-field`, `rust/zeroize`) and 34 exemptions. A broad sparse planner run remains unverified. Windows/macOS/Ubuntu package jobs and Kiln passed on the merged PR |
| TLS-F04f1 | Fail-fast direct Unix and Windows wrapper validation | Merged F04f plus unchanged F04b add/subtract and F04e multiply/reduction oracle checks; no change to the canonical Go executor. | Add POSIX `set -e` to `BUILD` so direct `sh ./BUILD` stops on either oracle or later validation failure. Join all validation commands on one native `cmd /C` `&&` chain in `BUILD_windows`, preserving `build-tool` and `needs-toolchain` metadata, so direct Windows execution also stops before downstream commands. Inject exit 23 at each Python oracle position in a disposable Unix wrapper copy and verify no later fake command runs; inject a failing `cargo test` and verify Clippy/rustdoc do not run. Run the real direct Unix wrapper successfully. The canonical executor already runs physical commands sequentially and stops at the first failure in [`runCommands`](../../programs/go/build-tool/internal/executor/executor.go); existing `TestRunPackageBuildStopsOnFailure` covers that behavior. This is direct-wrapper parity, not an executor change. No source/test/API changes, Windows-host execution claim, or TLS/security property. | Merged PR #20517: reviewed head `5e8b633f12e5c82fdac3291d8600cfc9dd31748e`; authoritative squash `ca161e69fd953499d4a6db966ea479769d9ec186`, single parent `fe47a68727556203706211b64119b0283d4407b1`, tree `bfed2474180fd5d5bd7999b47dff7ec040adfa40`. CI run `46438671286`, successful attempt 4: macOS build/test `142204929964`, Windows `142204931989`, Ubuntu `142205005598`, metadata `142204932257`, gate `142329039968`, and Books `141961820482` passed on the exact reviewed head. Attempts 1–3 had macOS canceled before runner/steps (jobs `141942917972`, `142068594281`, `142173394127`) and failed gates (`142061700272`, `142150867368`, `142202049800`); those retained outcomes are recorded, not replaced. Direct Unix BUILD passed the F04b/F04e oracle checks, Rust tests (6/6), Clippy, rustdoc, and Tarpaulin 100% (107/107). Disposable wrapper injections exited 23 for both oracle positions and Cargo test, with no downstream command. Windows wrapper behavior was exercised by CI; local Windows-host run is not claimed. No source/test/API changes, executor change, or TLS/security property.
| TLS-F04g | Normative P-256 field square and nonzero inverse contract | F04a canonical domain and F04d `mul_p` contract; mathematically independent of F04f implementation. | Add [the square/inverse contract](../tls-p256-field-square-inverse.md): square only as `mul_p(a,a)`; invert only on `[1,p)`, return typed `zero_field_element` for zero, prove uniqueness via Fermat, and pin exponent `p-2`. Specify a 256-bit exponent recurrence as math-only reference and bounded F04h evidence plan. No generic `pow`, implementation, timing claim, or secret-use approval. | Merged PR #20588: reviewed head `a41b5478c3bec0a87af69d447cea7b69e5838838`; authoritative squash `165cfe672885cee0d0dca9d0efb9ea6616d86846`, parent `1de2e1af4c5ce8724db7e0daa91f13b3482f8352`, verified expected tree `12461e9afe7069e0019bbc0ca3c50d93294109ae`; spec blob `23d88aac3b2d0b2de40968cff1806f794b9b9cde`. CI run `46567063430` attempt 1: detect `142368583574`, metadata `142390443324`, Ubuntu build `142390443658`, and gate `142415371120` passed. Books run `46567063271`, gate `142396349737` passed; build skipped because docs were unchanged. No retries. No implementation or security-property claim.
| TLS-F04h | Independent P-256 square/inverse oracle and bounded corpus | Merged F04g PR #20588, reviewed head `a41b5478c3bec0a87af69d447cea7b69e5838838`, authoritative squash `165cfe672885cee0d0dca9d0efb9ea6616d86846`; reuse F04e oracle conventions. | Independently check square and inversion against arbitrary-precision references and a separate exponent recurrence; pin 13 square boundary inputs, 12 nonzero inverse boundaries plus zero rejection, 4,096 deterministic nonzero samples, output/error digests, and oracle mutation controls. Interpret each sample SHA-256 digest as an unsigned big-endian integer, matching the explicit F04g contract. No candidate replay, exhaustive claim, proof, or timing claim. | Merged PR #20632: approved reviewed head `5d5e0234f988112de3515bb3c094fee0df5d6707`; authoritative squash `45509ada37d97b243e00b301e0e781c4a883ee46`, parent `9f0eee252cb513921a39b1d8e14e3324c9f345f0`, actual=expected tree `2694bae4768a08a1ecac23bed1422280502a2a7d`, reachable from fresh `origin/main`. CI run `46590603304` attempt 1: detect `142447222251`, metadata `142466308383`, real Ubuntu build `142466308602`, required gate `142480679774` all passed. Books run `46590603017`, gate `142465421463` passed; build skipped because no book changes. No Windows-host execution claim. The three corpus files are byte-identical to reviewed F04h commit `68fd1f34e0630a4d69b4967c25a4a98fd41fde30` (data tree `bb0a315057659bf2f6add53affff36a32fde4b45`). Pinned 4,811-byte fixture SHA-256 `be8435f99b622554a9369522944975a9d8e0cbb0056dc4dba67eec9c9d6c3051`; oracle check and three oracle mutation controls pass. Square inputs: 13 unique / 17 family memberships; inverse inputs: 12 unique nonzero / 15 family memberships plus one zero rejection; 4,096 samples per operation. Ordered receipts: square boundary input/output `1a874ec6125756f725d3739614964fc0d921f80a8aab7ae9e7b39d3ca9a49a15` / `2fdee4843203f25434d48e68107dbf06a98b220311912fddd25dbf31f16b8765`; inverse boundary input/output `89cf1ceda3b0da15c224823e57373551babb829e994b8571b943a6d4b4a481c4` / `13689ed9cf6faba95b53b6dcd9ead351d726415ff907dfa87f64e2e6b8ac26eb`; sample inputs `ee90da2de61890ee593bfe296f4d239a9bc3509e745f1c8a287b8bbf665cf3b5`, sample square outputs `e11deeb32f71f463c6bde66288439e6848d9f206a5ba8b09a96cc13071d99469`, sample inverse outputs `44ee90195ebdef29c145ce0e83a8a4651340ff7b6ea5cf6eea7eebf6707f5bd8`, and three mutation controls `57293984903c828c791ac5460e315e5da46ed9b9bc4b04cdf284bfe57aaff1b5`. No candidate replay, F04i implementation, proof, timing, or TLS/security claim |
| TLS-F04i | Rust P-256 square and nonzero inversion candidate | F04g merged PR #20588, authoritative squash `165cfe672885cee0d0dca9d0efb9ea6616d86846`; F04h merged PR #20632, authoritative squash `45509ada37d97b243e00b301e0e781c4a883ee46`; existing F04c/F04f field API. | Add [the Rust square/inverse candidate contract](../tls-p256-field-square-inverse-rust.md): `square(a)=mul(a,a)` and inverse on nonzero canonical inputs via the specified `p-2` recurrence, returning typed `zero_field_element` for zero. Replay the exact F04h boundary and 4,096 sample receipts through public methods; run three observed-result mutation controls. Keep all F04h rows in the mandatory optimized Unix and Windows BUILD replay, while scoped coverage uses fast tests. No general exponentiation, point operation, ECDH, source proof, timing/constant-time, or secret-use claim. | Selected release candidate directly on merged F04h squash `45509ada37d97b243e00b301e0e781c4a883ee46`; the 13-path implementation delta is from reviewed F04i archive `a6ba3a3edd0ca81d5090cf6217d3f06946f7ce30` (originally based on reviewed open-PR head `5d5e0234f988112de3515bb3c094fee0df5d6707`). Rust package tree is exactly `3a4fda40a75922252f121edf201ac9c2b0efcfeb`, matching archived candidate `57c946a35768f500f6dfa62f548bc364de92eb02`; Cargo dependency graph is unchanged (the manifest delta is package description only). F04h `cases.json` and `oracle.py` are unchanged (blobs `e6ba90bde6240b7dadb6aad429c161f77e749882` / `d06d55166ae1216272d0e545838c9ea755ed54e6`; original merged F04h fixture tree `bb0a315057659bf2f6add53affff36a32fde4b45`; the complete candidate data directory is `b9381165dd4571bb85cadbb1c99f3134eacff884` because only its README receipt changed). The archived full Unix BUILD receipt remains separate: F04b/F04e/F04h oracles; 4 Rust unit tests, integration tests 4/4, optimized 4,096-row replay 15.56 s, Clippy, rustdoc, Tarpaulin 126/126, and fmt check passed. A later source-exact isolated offline run used the same four-package closure and a 14-package lock; F04b/F04e/F04h Python oracles passed first, then `cargo test --offline --release --locked -p tls-p256-field --lib full_f04h_receipts_replay -- --ignored --nocapture` passed 1 test (4 filtered) in 14.73 s on the exact package tree. This is a focused replay, not a full BUILD rerun: no other package tests, Clippy, rustdoc, coverage, or Windows host run were repeated. Windows command-chain/metadata behavior was statically checked only. Fresh checks on this release branch passed the F04b, F04e, and F04h Python oracle `--check` commands. Focused Go selector/fallback and shared consumer-predicate tests passed with `go test . -run '^TestTlsP256FieldInputs' -count=1`, `go test . -run '^TestRepositoryInputPathsAgreeWithPredicates$' -count=1`, and `go test . -run '^TestRepositoryInputConsumersForChange$' -count=1`; this is not a full Go package suite. No source proof, timing, secret-use, or TLS claim.|
| TLS-F04 remainder | P-256 field squaring and inversion | Future scope decision after F04a-F04i; no additional implementation dependency is asserted. | Defer further square/inverse work beyond the F04g contract, F04h independent oracle, and F04i candidate sequence. Do not infer optimized or secret-safe behavior from these mathematical contracts or candidates. | Deferred |
| TLS-F05 | Required P-256 and recommended X25519 key exchange | F03-F04; selected implementation groups are explicit. P-256 is mandatory by RFC 9846 §9.1 absent an application-profile exception; X25519 is recommended. | Keep encoding rules distinct. For P-256, enforce the selected SEC1 encoding, canonical coordinates, on-curve and required subgroup/point checks with invalid-point controls. For X25519, implement RFC 7748 decoding/acceptance semantics, including permitted non-canonical u-coordinate inputs and all-zero shared-secret handling at the protocol boundary; do not apply P-256 rejection rules. Test against independent vectors and state exactly which group(s) the profile supports. No generic curve framework implied. | Proposed; depends on F03-F04 |
| TLS-F06 | SHA-256 primitive boundary for TLS | Existing repository implementation inventory and API review. | Pin digest behavior and bounded streaming semantics; run applicable published vectors, chunking equivalence, empty/boundary cases, and negative API tests. Review aliasing/state reset. A hash vector suite is not collision-resistance proof. | Proposed |
| TLS-F07 | HMAC-SHA-256 | F06. | Independent published vectors, key-length and message boundaries, verify/truncation rules where used, and constant-time tag comparison contract. Zeroization and key handling reviewed. | Proposed; depends on F06 |
| TLS-F08 | HKDF Extract/Expand | F07; F01 encoding remains a separate tested serialization dependency for TLS use. | RFC algorithm vectors plus empty/maximum legal input cases; enforce output bound, label separation, and PRK/OKM handling. TLS-specific labels are composed only through F01. Does not establish handshake state correctness. | Proposed; depends on F01, F07 |
| TLS-F09 | AES-GCM AEAD boundary | Existing AES primitive inventory; F03 as needed by implementation. | Published vectors, nonce/tag/AAD/ciphertext boundary cases, invalid-tag rejection with no plaintext release, nonce uniqueness ownership contract, and timing/side-channel review for supported targets. No claim that callers satisfy nonce policy automatically. | Proposed |
| TLS-F10 | ChaCha20-Poly1305 AEAD boundary | Existing primitive inventory; F03 as needed. | Published vectors, counter/length boundaries, invalid-tag rejection with no plaintext release, nonce ownership contract, and target review. Does not imply TLS record integration. | Proposed |
| TLS-F11 | Signature arithmetic/verification on typed keys | F06 and selected hash; typed public-key input is supplied by fixtures, not parsed from X.509. | Specify each scheme's verification encoding and bounds, with valid/invalid signatures, algorithm/key mismatch controls, and an independent oracle. First bounded slice may cover only the no-PSK pilot's certificate-verification schemes. RFC 9846 §9.1 mandatory certificate/CertificateVerify schemes remain tracked as a full-profile requirement. No certificate parsing or signing API is implied. | Proposed; depends on F06 |
| TLS-F12 | TLS 1.3 key schedule and traffic-secret derivation | F01, F07-F08. Accepts an independently computed transcript-hash input; does not own transcript parsing or depend on AEAD. Initial pilot covers no-PSK only; PSK modes, resumption and 0-RTT are later separately scoped work. | Derive no-PSK early/handshake/master/application/exporter secrets from bounded input secrets and supplied transcript-hash bytes, with independently checked fixtures, labels and failure behavior. Keep PSK/resumption/early-data unsupported and fail closed in the pilot. RFC 8448 traces are supplemental. Record-traffic key/IV derivation, sequencing and AEAD remain in F16. No handshake parser/state-machine claim. | Proposed; depends on F01, F07-F08 |
| TLS-F13 | Transcript hash, handshake encodings, and core state transitions | F06; F12 consumes the separately supplied digest input. | Bounded handshake message parser/encoder and transcript updates with canonical lengths, fragmentation-independent transcript bytes, illegal ordering and truncation controls, and state-transition table. Only listed messages/states supported. | Proposed; depends on F06 |
| TLS-F14 | Key shares, supported groups, PSK modes, and negotiation policy | F05, F12-F13; only declared groups and modes. | Negotiation rejects duplicate, unsupported, malformed, or policy-forbidden inputs; test downgrade/selection controls and key-share validation. State extension and PSK identity limits. No resumption or 0-RTT claim unless separately specified. | Proposed; depends on F05, F12-F13 |
| TLS-F15 | Certificate parsing, path validation, and server identity composition | Existing X.509/identity specs and implementation inventory; F11 typed-key verification is complete first. | Explicit DER/resource limits, path-building/trust-anchor policy, validity-time source, name constraints and identity rules; malformed certificate and chain fixtures; compose with `tls-server-identity` without upgrading SAN match to trust. No system-root parity claim absent per-platform evidence. This is a separate integration milestone after F11, so there is no F11/F15 dependency cycle. | Proposed; depends on F11 |
| TLS-F16 | Traffic-key derivation, TLS record protection and alert handling | F09/F10, F12-F13. | Derive record traffic key/IV from traffic secrets; specify sequence/nonce derivation, AEAD associated data, limits/key updates and alert behavior; reject tampering, truncation, overflow, and wrong epoch. No application-data stream claim beyond tested record transitions. | Proposed; depends on F09-F10, F12-F13 |
| TLS-F17 | Client/server handshake composition and platform boundary | F14-F16 and `tls-platform` contract reconciliation. | Split into row-sized child PRs: **F17a**, first no-PSK client handshake over deterministic in-memory transport (pilot only); **F17b**, server flight/peer composition; **F17c**, full declared-profile reconciliation and interoperability. Each child has bounded states/messages, time/resource limits, alerts and close/error behavior. F17a is not RFC-wide compliance; F17b/F17c must show §9 matrix including mandatory items and justified SHOULD deviations before an endpoint claim. No production claim follows from unit composition. | Proposed; depends on F14-F16 |
| TLS-F18 | Wider conformance, differential and interoperability evidence | Declared profile in F17; 18 language rollout; independent implementations and platform matrix selected. | For every supported language lane, inherit VER04i Layer A portable corpus + sabotage controls, Layer B native `pbt-v1`/`fuzz-v1` where the lane has those engines, and Layer C only the actual bounded proof labels/evidence. Apply VER29 contract linking when composed packages assume lower claims; use VER30's per-lane rollout/inventory, not a parallel evidence registry. Compute any release tier with VER31; this backlog authorizes no publication, and VER00 §12.1 remains authoritative. VER33 is still draft: its ADL algorithm-profile gates are not in force until approved; then apply only to algorithms opting into that profile. Record OS/provider/compiler/target baselines and unresolved timing, trust-store, clock, and interoperability assumptions. Passing means only declared-profile conformance on named lanes/targets. | Proposed; depends on declared F17 profile and lane evidence |

F04a merge receipt: PR #20457 reviewed head
`63babf5f48661bfbd6da728481b636e2ed7cf5c2` merged as squash
`6e228ee4706192290d702740cbac15bd58baa746` with tree
`c75ee37ed37c20bb57ab412858146a252f369341`. Required CI run
`46317146545` job `141561308595` and Books run `46317146433` job
`141559679638` passed. F04b is based on this actual merged tree and remains an
independent oracle/corpus change; it does not promote oracle output to a Rust
candidate or implementation claim.

## Dependency and prioritization notes

F01 is intentionally first: TLS uses a compact, independently testable encoding
for HKDF labels, and the Rust encoder already exists. Its spec-first child F01a
specifies the public encoding contract; F01b adds a provenance-bearing corpus
and independent byte derivations. F01b must not add an encoder replacement,
decoder, or API. The pre-existing Rust unit tests exercise encoding, including
boundaries and output-buffer behavior; their presence is discovery context, not
a corpus receipt. F02 then checks the canonical vectors against a real
second-lane public API as well as a separate independent oracle replay. F03-F11
establish mathematical and cryptographic leaves; F12-F16 compose secrets,
handshake messages, identity, traffic keys, and records. F17a is the first
no-PSK client composition, followed by server/full-profile children; F18 is the wider conformance phase. Independent
leaves can proceed in parallel only after their chosen implementation and
oracle dependencies are explicitly reconciled.

F02 fixture-selection probe: a local synthetic diff changing only the canonical
F01b `cases.json` selected both `rust/tls13-hkdf-label` through normal package
path matching and `python/tls13-hkdf-label` through the exact repository-input
registration. The emitted plan had 153 affected packages because the Rust
crate's ordinary dependents were included; this is normal dependency
propagation, not a TLS-wide evidence claim. A later optimization may scope this
specific test-only corpus input and cache re-selection so it does not propagate
through Rust dependents, but F02 does not change generic selector behavior.

Backlog receipt: PR #20269 merged as squash commit
`5bfd7a52089491bc2ca1b55fd3267389935ffd34` from reviewed head
`795732ecd93594b4b77051b6f5ad99bacae03014`. The CI gate was run
`46174216962` (job `141071389408`) and Books was run `46174217076`
(job `141069232600`). This receipt records backlog integration only. It is
not evidence for a TLS implementation or security claim.

F01a receipt: PR #20271 merged as squash commit
`6c43f7ad8bfa2131bdf0f9a2b6e5a71cbadf9afb`, matching reviewed head
`b023621d51f58dc802a583111af580a7cc13affc`. CI gate `46175617982` / job
`141085781368` and Books gate `46175617859` / job `141074021843` passed.
Discovery: Warrant corpus v2 currently refuses `inout` at generator lowering
until CV2-S12, already owned in the portable-Warrant backlog. Any later adapter
path may need a separate borrowed-result reconciliation. F01b remains a finite
JSON/oracle/Rust-test path independent of that tooling and makes no proof claim.

F01b receipt: PR #20275 merged as squash commit
`3baba5ad50d84fd2f9d597b7c50d5bf17d07ad8c`, matching reviewed head
`744edc79df1af79f2e79ecbd3855eb35971d275e`. The exact CI gate run was
`46181687947` / job `141100463904`; Books was `46181687909` / job
`141092529204`. This receipt covers corpus and Rust API checks only. F02's
Python implementation contract is recorded in
[`tls13-hkdf-label-python.md`](../tls13-hkdf-label-python.md); fixture selection
for both consumers must be proven through the repository's registered narrow
external-input rules, or delivered as a separate dependency if that requires
broader infrastructure work.

F02 receipt: PR #20280 merged as squash commit
`ecbbcd8c78188cbdd5ef7f685d92a1cda4357f54`, from reviewed head
`1cdcc71a963c3b40007c48f964b8e26b25163b88`. CI gate `46186946376` / job
`141113690799` and Books `46186946366` / job `141108933674` passed. This
receipt records the second-lane encoder replay scope only; it does not establish
F03 arithmetic behavior or any TLS conformance claim.

F03a receipt: PR #20284 merged as squash commit
`127bfe7757e0728ced6a0304b3ddc34854f50126` from exact reviewed head
`963ca7ccef9bd9be6aafa8ff1891d64be4dbcf15`. CI gate `46189332928` / job
`141118369891` and Books `46189332935` / job `141116396443` passed. This
receipt covers the docs-only mathematical contract; it does not establish
candidate behavior, generated proof, or timing properties.

F03b receipt: PR #20288 merged as squash commit
`4d3dd1bf0829117f3aaf6fc4bc91b585814bc5da`, matching reviewed head
`74597576f4f7e2d630d4c81f370f3694e1d73896`. CI gate `46191862214` / job
`141126325998` and Books gate `46191862161` / job `141124341203` passed. This
receipt covers independent oracle validation, deterministic domain receipts,
and pinned vectors; it does not test a candidate implementation.

F03c receipt: PR #20337 merged as squash commit
`0acc20243476a2dea5b1cbee6035a8bcda078a9d` from reviewed head
`e7774e6366de7facd8f32d1c7f833a1436821c51`. CI gate `46245615973` / job
`141352660160` and Books gate `46245615892` / job `141295719223` passed. Its
initial Ubuntu CI attempt, run `46229751393` / job `141244858717`, had all tests
pass but failed the default workspace-wide Tarpaulin threshold at 0.46%.
F03c fixed coverage selection with the LLVM engine and the workspace-relative
`tls-limb-arithmetic/src/*` source filter while retaining library and
integration targets and the 90% floor; pinned Tarpaulin 0.37.2 then reported
53/53 lines (100%) locally. This is candidate replay evidence, not a proof.

F03d1 route discovery: a direct test-only miter can use the existing
bit-blaster/CDCL/DRAT APIs without A3 or candidate changes; its result is only
about the finite circuit model. The current Rust/WIR route cannot link F03c:
VER25a/b has no `u128` WIR type, custom enum/`Result` and struct lowering are
unsupported, and symbolic WIR rejects remainder even though comparison is
available. Source linkage stays a separately blocked child; no backend is
widened for the finite model check.

F03c coverage follow-up: PR #20337 at source head
`973a834f08fc073f834bb4449bdb0a498517b1d6` failed Ubuntu CI run `46229751393`
/ job `141244858717`: Tarpaulin measured 0.46% because its default ptrace scope
included unrelated workspace files. The package BUILD now uses the LLVM engine
and includes only `tls-limb-arithmetic/src/*` while running both library and
integration targets; retain the 90% package source threshold. This is a
coverage-selection correction, not a behavior or proof result.

F03d1 receipt: PR #20372 merged as squash commit
`6b697fba6ada850a0426edcb27dcc0ad097dc373`, from exact reviewed head
`36dae95162d97d2f57d5470b4e839a727f0d91d5`. CI gate `46266560327` / job
`141382911003` and Books gate `46266560228` / job `141357792225` passed.
The finite model tests checked add/sub miter certificates and mutation
witnesses at 4/8/32/64 bits. This is model-only evidence and does not link the
Rust source or establish a timing property.

F03e1 receipt: PR #20380 merged as squash commit
`89a654f1cc1d4fb88df0eceb1f2bf15e5ad1e2f9`, from exact reviewed head
`bf13731cc6a21034123531a2695ca66d8dfefb61`. CI gate `46275453557` / job
`141388111008` and Books gate `46275453428` / job `141385665677` passed. This
is the docs-only mathematical contract; it does not establish candidate
behavior or arithmetic evidence.

F03e2 local receipt: from the repository root, run
`python3 code/specs/data/tls-fixed-width-limb-multiply/oracle.py --check`.
The pinned fixture SHA-256 is
`301634b13869537d95b9e412dced39c6e7dac7e0382fcbd651e40687c5ac2a18`; the
runner checked 153,088 generated operation rows, 48 per-label invalid-domain
cases, and three observed-result mutation controls. The direct arbitrary-
precision oracle and independent shift/add checker agreed for every generated
case, and all per-domain input/output count and digest receipts matched. This
is oracle validation only. Rust package replay is implemented locally under
F03e3. This establishes no timing property or proof claim.

F03e2 merge receipt: PR #20385 merged as squash commit
`8deb7efbfe8aa98d094e6f6691e95a94d4d11938` from exact reviewed head
`fab6152e30e5d91104b6b820cf4d4d7c01394494`. CI gate `46279384388` / job
`141408897775` and Books gate `46279384406` / job `141398432686` passed. The
fixture remains unchanged at SHA-256
`301634b13869537d95b9e412dced39c6e7dac7e0382fcbd651e40687c5ac2a18`; this is
finite oracle validation only.

F03e3 local receipt: on `codex/tls-f03e3-rust`, spec commit
`a65f899ade30e119c722797868f75f7dc65a2962` precedes implementation commit
`3921fd99c2b72650ce532ce921d0a77068b6c33e`; latest code/routing commit is
`5a6f0a3f38b78f09a3d7322db347232c57ded002`. Run `bash BUILD` from
`code/packages/rust/tls-limb-arithmetic` for both independent Python oracle
checks, package tests, Clippy, rustdoc, and the scoped Linux LLVM Tarpaulin
gate. The Rust integration test replays all eight pinned F03e2 operation/width
streams; results match the unchanged count and input/output digests. The local
dry-run from `code/programs/go/build-tool` selected exactly
`rust/tls-limb-arithmetic` (1 would-build):

```sh
go run . --root "$(git rev-parse --show-toplevel)" --dry-run --diff-base 8deb7efbfe8aa98d094e6f6691e95a94d4d11938 --language rust
```

This remains local candidate validation, with no timing or source-proof claim.
Post-merge replay at `27828d26db4e1d7547643c28299c957619e77922`: the same
`bash BUILD` completed both Python oracle checks, Rust tests, Clippy, rustdoc,
and Linux LLVM Tarpaulin (79/79 lines, 100%). Using the installed Go 1.26.1
toolchain, the targeted historical-vector and TLS-routing tests passed, and
the build-tool dry-run selected `rust/tls-limb-arithmetic` (2 changed / 14
affected; orphan checks passed). Both the focused historical-vector/TLS-route
tests and full `go test ./...` passed on Linux; the root package took 69.037s
and all internal packages passed. No Windows rerun is claimed here. The
default `/usr/bin/go` is an unrelated wrapper and is not used for these runs.

F03e3 local CI failure receipt: PR #20394's exact reviewed head
`bfc18cc5b86d19a06724e7eb89a2c1c049ecca8a` had Windows workflow run
`46284701056`, job `141422840058`, fail in the pre-existing Go build-tool
tests `TestHistoricalWebVectorsSelectionHashAndKilnInputsAreExact` and
`TestGoHistoricalWebVectorsSelectionHashAndKilnInputsAreExact`. The checkout
was on `D:` while `t.TempDir()` was on `C:`, so `filepath.Rel` returned its
cross-drive error. The TLS candidate was not reported failing by this job.
The prerequisite fix from PR #20408, exact reviewed head
`49e43b72c0414169cfe276af4363210f556249e4`, merged to fetched `origin/main` as
`ddfe25553e4b597cdf44668d99d626dc29197ae6`. Its CI gate `46287975373` / job
`141452747256` and Books gate `46287975341` / job `141431986389` passed. The
F03e3 branch merged that main at `27828d26db4e1d7547643c28299c957619e77922`;
the repair was included in the final reviewed F03e3 head. The original
failure and separate repair remain recorded here as history; the final Windows
job passed. The final PR #20394 merge receipt is squash commit
`0457495997478637afaaf677369733d0ec2c2fb7` from reviewed head
`9109806de0300c4503086fd96e5bbb85ddb52979`; its tree is
`fa189bf59af0c65c8a2524f7ab78ddb5bf4d2018`, matching the verified merge tree.
The CI run `46302725347` / required CI-gate job `141503853152` passed, including
`build (windows-2025)` job `141483355772`; Books run `46302725342` / job
`141484697054` also passed. This merge evidence establishes only the reviewed
F03e3 candidate and gates, not TLS endpoint behavior. See lesson
[`Keep Go filepath.Rel test roots on the same Windows drive`](../../../lessons.d/keep-go-filepath-rel-test-roots-on-the-same-windows-drive.md).

Portability follow-up, after the Rust replay: F03b's 64-bit JSON operands
include values above `2^53 - 1`. Rust `serde_json`'s `u64` path preserves those
values, but future JavaScript or other binary64-backed JSON consumers must use
lossless decimal strings/hex or a lossless integer parser and include a boundary
control. This is a later lane concern, not a change to the Rust corpus here.

The current `tls-platform.md` describes OS-backed TLS and is not evidence for
any lane above. `tls-server-identity.md` specifies a narrow already-decoded SAN
matching primitive; it is not certificate parsing, path validation, or chain
trust. Repository cryptography specifications such as
[`msg-crypto-foundation.md`](../msg-crypto-foundation.md) are educational design
material until a TLS lane explicitly maps an implementation and evidence to
the relevant normative requirements. Keep those boundaries visible in future
status updates.

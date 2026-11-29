# Warrant algorithm definition language (VER33): backlog shard

Authoritative queue for [VER33](../VER33-warrant-algorithm-definition-language.md), cut by the
owner's decomposition rule: **every row is one PR of about 100 to 400 lines** that fits the
existing architecture; a row that would be larger is split. Spec before dependent code. The
owner's 2026-11-29 chat authorizes implementation/PR/auto-merge work on the roadmap, including
safe independent pure/scalar slices. This answers the general approval gate; it does not supply
cryptographic signatures or waive release criteria, and an item with an explicit prerequisite
remains blocked until that prerequisite is specified. Rung names
A0 to A4 are VER33 section 1; `PIF-*`, `KRN-*`, `G-M*` are VER32 and VER11a ids; `CVM-*` are
VER34 ids; `WX-*` are VER04 family ids. Buckets are VER31's `a|b|c`.

The main [VER-BACKLOG.md](../VER-BACKLOG.md) carries a pointer and the milestone headings only.

**Follow-up 2026-11-24** (rows changed by the cross-spec follow-up: ADL-002, ADL-004a, ADL-006a,
ADL-006b, ADL-008a, ADL-010, ADL-012a/b, ADL-013 to ADL-015, ADL-031, ADL-060 split into ADL-060a
and ADL-060b, G-M2; each says so in its own row). **K1 now means native words and `lits` with no
`Init`**; the `Init` tier (named K2 in VER33 4.2) is ADL-060b only.

**Named follow-up specifications (backlog items, not files yet):** **VER33a** (lifters:
interface, subset registry, the one kernel-side grammar interpreter with each lane's grammar as
data, export and whole-unit rules, build profiles; ADL-030) and **VER33b** (the ADL-WIR value
encoding, `outcome`, `Refines`/`Equiv`, certificate format, trap identity; ADL-020).

**Expanded end goal (coordinator scope, 2026-11-29):** Warrant should define algorithms,
data structures, and eventually programs; generate idiomatic packages across all 18 repository
language lanes; and attach checkable evidence for functional behavior, security properties
including relevant CWE classes, and composable contracts. Preserve the existing test-generator
path as the immediate usable rung while the model, source-link, proof, and generation rungs are
built. This is the direction for the roadmap, not a claim that every lane or program feature is
specified or implemented. “May stay at A0/A1” for dynamic lanes describes the current staged
implementation limit, not completion of the all-18-lane end goal. Program state/effects and their
proof relation remain future scope under ADL-061; compositional algorithm work depends on ADL-047
and ADL-050/051 plus G-M3a/b.

## Coordinator queue (2026-11-29)

Statuses distinguish work merged to `main`, open PRs, local warehouse branches and pending CI.
“Ready” means the item can be started when its listed prerequisites hold; it does not mean its
release evidence is signed. Existing row IDs remain authoritative; PIF-003e's `.1` and `.2` are
bounded child slices of that existing item, not new evidence or rung semantics.
Priority is currently (1) security and CI repairs before enabling proof loading, (2) the bounded
ADL core/helper work, and (3) independent differential-harness preparation. Direct kernel-reader
proof tests can proceed while integration validation waits, but no warehouse result implies
that a release gate or proof-chain guard is cleared on `main`.
Next priorities: babysit the ready P0 quota PR, validate the full-loader promotion against that quota, and finish the refreshed `.6b` source comparison before its spec. The full-loader leaf removes the early `ProofSideUnsupported` refusal only after quota, R-GOL-4, registry, and base/full checks pass; keep `main` guarded until the quota and loader parents land with required checks. Publication of loader integration waits for quota PR #20458 to land. Preserve certificate spec bytes through its normal-merge repair. PIF-LIMIT-001 is open as PR #20458 at `0e73947e1f06b4f16ddce201e07d502a4094a390`; root/security and scoped tests passed, with new CI pending. The #20406 Windows delivery repair is pushed at `b557379f0c7d0746b438f8b997acd9ebe703541a`; full local Go/Rust/sync/corpus/lesson checks and exact-head security passed, but its new CI remains pending. Do not rerun the stale Windows failure, bypass it, or cancel it. PR #20434 receipts merged as `64594aae1d0b3c0144d9c6a0ddbca503b440301a`; controls PR #20438 merged as `2dbffa8103e493c97a630effadc226195ad9cbac` and still refuses proof loading before resolving chain files. PR #20409 repair `40c8d48ff47159c3fcd6579986c631ad2ccb7d91` passed root/security and local Go/vet, sync and corpus checks, is pushed and mergeable, with CI pending and guarded auto-merge enabled. PR #20437 has guarded auto-merge enabled with only its required CI gate pending. PR #20441 repaired head `406c710892099743839b13f28ce02ef8f514ff5b` preserves the original contract bytes, passed root/security review, and is pushed with CI pending; no merge is claimed. The standalone VER33c ADL-020.3a spec `28e346ad94c1610e7bd2dc1fe9531f774e6f001b` passed root/Astra review; strict-diagnostic implementation is authorized and active, without authorization/rule execution or certificate acceptance. `.6a` source `17cd7f9b` and full local integration `322a414ae1ea616bc6b1e70303a71c74d5f1cd40` passed the scoped reviews/checks; no order artifact/API/CLI was emitted. Next math item `.6b` remains pre-spec: refresh/compare the full proof-loading warehouse against `322a414a`, resolve inherited PIF conflicts, then review the concrete spec before any math implementation.
Observer implementation `918278ce` still has no separate PR; parent spec #20443 remains open. PIF-007b.2b spec `19d6a890` is frozen after root/Astra review, and bounded local implementation is active: compare the existing six declaration golden source bytes, accepted Library/Reviewed inputs, typed ordered kernel attempts and complete Environment structure, plus ordinary/observed reports and verdicts. Unsupported cases are inconclusive; invalid-prefix, Claim, ProofSide, inductive, polymorphism and broader oracle classes are excluded. This does not close PIF-007. Controls PR #20438 merged as `2dbffa8103e493c97a630effadc226195ad9cbac`; it still refuses loading before resolving chain files. PR #20437 has guarded auto-merge enabled with only its required CI gate pending. PR #20409 repair is pushed at `40c8d48ff47159c3fcd6579986c631ad2ccb7d91`, mergeable and guarded-auto-merge enabled, with new CI pending. PR #20441 repair `406c7108` preserves the normative contract bytes and passed root/security; new CI is pending. #20440 and #20443 remain open as recorded below.
The new observer assembly `7ccf6262` (main `4dc876bf` plus reviewed observer `918278ce`) passed
both modes, kernel/ADL/PIF/Warrant grammar tests, 14 selector checks, CI-registry 20, boundary,
corpus and Go checks; this remains a local warehouse, not publication. The prior `c85f27d6`
integration passed its own full scoped suites on main `21e0e622`. Core repair `b557379f` has passed full
local suites/security and is pushed as #20406 with new CI pending. `.4b.1` is frozen at `b87bb291`;
`.4b.2` is frozen locally at
`be88f380` after root, Astra math/digest/test, and security review. `.5b` D/neg preparation is
frozen at `f66b6c7f`; root/Astra/security passed, with producer and tests unchanged from `bda52d6`
(52 full and 2 focused tests). `.5c` full assembly `b7842aef` on main snapshot `24099a73` plus
approved head `0a3c7552` passed full-view boundary/corpus, Rust, Warrant grammar, fmt/clippy and Go
route/vet validation; only the new additive file was added, with old bytes unchanged. `.5d`
multiplication is frozen at `43e273a6`; root/Astra/security, focused tests and full integration
`6cb118df752d410e5d6d17bd45b68d269b4db94e` on main `09859800` passed ADL/PIF/kernel, observer,
Warrant grammar, fmt/clippy, 14-selector, 20-registry, full boundary/corpus and Go/vet checks with
11 expected paths and no conflicts. Local work proceeds under existing authorization;
publication waits for `.5a` landing and exact prefix parents.
PIF-007b.2a observer integration `7ccf6262` passed root source read, Astra/security, 10 observer
plus 6 ceiling tests, full modes, selector/registry and complete-view validations; it is not a full
grammar differential. Local observer proposal and implementation work may proceed under existing authorization after the
relevant spec is reviewed; publication waits for required parent PRs and CI to land. This does not
change completed `7ccf6262` validation. No publication/mega-PR. L1 obligations
remain before additive L2 and multiplicative L3; generic Go structured-command support remains
deferred P2. No G4/full ADL-004a/G-M1 completion is inferred.
PIF-007a remains a narrow local preparation subset, not a differential result; PIF-007b still
requires the original full pre-dispatch observer gate. A shorter certificate cannot stand in for
eventual claims on their complete consuming bases.

**Source census finding (2026-11-29; read-only):** the real `logic-gates-model.warrant` has 19
model definitions, `GateError`, and 34 claims. `ref_not`, `ref_and`, `ref_or`, and `ref_xor` use
exact Int `add`/`sub`/`mul` in addition to equality; preserve them as independent reference
oracles. The first gate model therefore needs exact Int arithmetic and typed constructor,
flat-pattern, and nested-match support ahead of otherwise-unused Nat ordering/`foldRange` work.
VER04/04d semantics return `Int` for every Nat/Int `+`, `-`, `*`, and unary `-` combination,
including Nat/Nat operands; widen each Nat operand with `Int.ofNat`. The signed-difference route
avoids Nat ordering or truncation prerequisites. ADL-004a.5a records this mapping and its exact
equations before code; `.5b`–`.5d` are separately bounded implementation slices below. Preserve
the source `ref_*` formulas unchanged. This reprioritization waives none of the outstanding
ADL-004a prelude/G4 conditions for production acceptance.

The `.5a` spec must make these constructor equations explicit (write `+` for the pinned
`Pif.Nat.add`, whose recursion is on its second argument):

```text
Adl.Int.subNatNat 0 0 = Int.ofNat 0                 Adl.Int.subNatNat (Nat.succ m) 0 = Int.ofNat (Nat.succ m)
Adl.Int.subNatNat 0 (Nat.succ n) = Int.negSucc n    Adl.Int.subNatNat (Nat.succ m) (Nat.succ n) = Adl.Int.subNatNat m n
Adl.Int.neg (Int.ofNat 0) = Int.ofNat 0
Adl.Int.neg (Int.ofNat (Nat.succ n)) = Int.negSucc n
Adl.Int.neg (Int.negSucc n) = Int.ofNat (Nat.succ n)
Adl.Int.add (Int.ofNat m) (Int.ofNat n) = Int.ofNat (Pif.Nat.add m n)
Adl.Int.add (Int.ofNat m) (Int.ofNat (Nat.succ n)) = Int.ofNat (Nat.succ (Pif.Nat.add m n))
Adl.Int.add (Int.ofNat m) (Int.negSucc n) = Adl.Int.subNatNat m (Nat.succ n)
Adl.Int.add (Int.negSucc m) (Int.ofNat n) = Adl.Int.subNatNat n (Nat.succ m)
Adl.Int.add (Int.negSucc m) (Int.negSucc n) = Int.negSucc (Pif.Nat.add m (Nat.succ n))
Adl.Int.sub x y = Adl.Int.add x (Adl.Int.neg y)
Adl.Nat.mul m 0 = 0
Adl.Nat.mul m (Nat.succ n) = Pif.Nat.add (Adl.Nat.mul m n) m
Adl.Int.mul (Int.ofNat m) (Int.ofNat n) = Int.ofNat (Adl.Nat.mul m n)
Adl.Int.mul (Int.ofNat m) (Int.negSucc n) = Adl.Int.neg (Int.ofNat (Adl.Nat.mul m (Nat.succ n)))
Adl.Int.mul (Int.negSucc m) (Int.ofNat n) = Adl.Int.neg (Int.ofNat (Adl.Nat.mul (Nat.succ m) n))
Adl.Int.mul (Int.negSucc m) (Int.negSucc n) = Int.ofNat (Adl.Nat.mul (Nat.succ m) (Nat.succ n))
```

Mixed-sign multiplication uses `Adl.Int.neg (Int.ofNat (...))`, so the zero case is canonical through
`Adl.Int.neg` on the `Int.ofNat 0` constructor. Every source-level Nat operand is explicitly widened
by `Int.ofNat` before the corresponding Int operation; these equations do not
change the source oracle definitions or prove ADL-008a algebraic laws.

Two future test-only diagnostics are proposals, not assigned work or IDs: (1) census the whole
real parsed/check_warrant AST for capabilities/dependencies with source locations; then (2) test
the actual typed `to_bit` term vertically at -1/0/1/2 and mutate source literal 1 to 2. Neither
creates a production model or certificate. Assign a spec/backlog leaf before implementation or
keep the proposal in the warehouse.

| Priority / ID | Status | Next concrete outcome |
|---|---|---|
| P0 / PIF-TRUST-001 | **Merged PR #20398 exact head `0574c63cce59456ec85d326da6296ef1324e48a3`; merge `4a1a74b9259c07614ae90f57de75db26c5bf2da8` after guarded auto-merge and required checks** | Fixes the standalone `pif-check` report that labels a base `signed` merely because an unsigned `--signoff` file was supplied. The report says `signoff-checked` for that state; signature authentication remains distinct and validation is not weakened. The merge records this metadata fix only; it does not add cryptographic verification. |
| P1 / ADL-004a | **PR #20406 delivery fix pushed at `b557379f0c7d0746b438f8b997acd9ebe703541a`; full Go/Rust/sync/corpus/lesson checks and exact-head security passed; new CI pending** | The original head `9c03d03dfb50e25084a34308f1761fe03a52d43b` failed Windows job `141478854916` / run `46294116179`: two HistoricalWeb Kiln tests used `C:\` TEMP paths outside the `D:\` repository checkout. Fix `ddfe25553e4b597cdf44668d99d626dc29197ae6` landed on `main` via #20408 and is included in the repair. Do not rerun the stale failure, bypass/cancel it, or claim the PR green before its own required checks pass. |
| P1 / ADL-004a.2 | **Reviewed/security-passed head `ca4b323`; local only until PR #20406 lands** | Add `Nat.beq` to an appended L1 subfile, emit its universal constructor equations (four definitional reduction facts), and add prefix tests. Before the first L1 signing, specify the physical ordered members `[adl-core.pif, adl-nat.pif]` as L1: each imports the full prior prefix, consumes one of the 65 chain slots, and has its own role-qualified allow-list/rules pin. A sign-off does not auto-extend to a longer prefix; a model on the longer prefix must be regenerated and re-signed. Later published layers append to the global tail; never insert before one already published. This is an L1 materialization choice, not a permanent one-file-per-helper rule. |
| P1 / ADL-004a.3 | **Split into .3a/.3b; G4 remains open until .3b passes** | The full universal `Adl.Nat.beq_spec` reflection theorem remains the gate condition; the constructor equations alone do not satisfy it or G-M1 signing conditions. Keep the signed base `[prelude, core, Nat]` immutable. Put proof code in an unsigned `ProofSide` file after the exact base, not in another signed meaning layer; any consumer using a longer base must regenerate imports for the full prefix. |
| P1 / ADL-004a.3a | **Frozen local head `94141e14aac9370c4f75a0f744245edc29da5e3a`; Astra math and delta-security reviews passed; combined validation at `271a00781ca27708f6b433091a341407b30f23e3` passed 328 docs/209 cases** | Generates proof-only helpers `false_ne_true`, `succ_congr`, and `∀ n, beq n n = true`, using the approved `Eq.rec`/`Nat.rec` strategy. Seven focused tests and 21 package tests pass; complete combined ADL/checker tests, fmt/clippy, Go boundary/routing/vet and `validate-corpus` all passed. This helper slice alone does not complete ADL-004a or G-M1. |
| P1 / ADL-004a.3b | **.3b.1 and .3b.2 reviewed on the short Nat base; G4, full ADL-004a and G-M1 remain open** | The 430–610-line estimate is split into bounded proof work. Soundness/completeness helpers belong in `.3b.1`; the paired universal theorem and exact Claim/evidence gate belong in `.3b.2`. `.3b.2` does not carry a signature. Any longer consumer must regenerate/recheck the Nat goal and proof against its extended base. A shorter fixture cannot silently discharge G-M1 on its complete base. |
| P1 / ADL-004a.3b.1 | **Frozen at `b385`; root-focused, Astra and security review passed** | Prove `beq` soundness and completeness in a proof-only file after the exact `[prelude, core, Nat]` base, with direct kernel-reader tests. Exact theorem types are checked by definitional equality; no paired `beq_spec` Claim is emitted. This slice does not complete ADL-004a or G-M1. |
| P1 / ADL-004a.3b.2 | **Frozen at `9e8d51e03e109f476553ebbb6e2ba749cab9001e`; six root-focused tests, Astra and security review passed** | Prove paired universal `beq_spec`; emit the final local Claim and check its type against the independently expected full goal/CTE/digest, exact chain and aggregate, plus negative evidence. The rehashed weaker-goal case is rejected as `DisplayBindingMismatch`. This validates only the short `[prelude, core, Nat]` base and carries no signature. The chosen E7-helper route for G-M1 is conditional on PIF-002b/PIF-003e: regenerate helpers and Claim after the complete G-M1 base including model/axioms, check exact goal and footprint, recompute base/aggregate and sign-off when applicable. Neither .3b.1 nor .3b.2 alone completes ADL-004a or G-M1; the full gate remains open until .3b.2 and all other prerequisites pass. |
| P1 / ADL-004a.4a | **Frozen local head `ae6539565abedd6c78222378973813096e7932f6`; root, Astra and security review passed; seven root-focused tests pass** | Define `Int.beq` plus four universal constructor equations after signed definitions `[prelude, core, Nat]`, because the actual gate model compares `Int` values with `0` and `1`. Append the finite initial L1 member `adl-int.pif` after Nat with the exact full canonical imports for the preceding three files; do not rewrite existing bytes/signatures, import unsigned proofs, or claim Int reflection/G4. This definition needs no unsigned proof prerequisite. Use nested `Int.rec.{1}`: same-constructor cases return the corresponding `Nat.beq`, mixed constructors return false. The exact Nat/L1 signing order remains subject to its separate spec; this leaf does not waive other missing helpers or complete ADL-004a. |
| P1 / ADL-004a.4b | **Split into .4b.1 and .4b.2; G4, full ADL-004a and G-M1 remain open** | The proof-only Int reflection work and the canonical paired-Claim/evidence work are separate bounded slices. The latter must use the complete extended base and cannot reuse the short Nat-base fixture as evidence. |
| P1 / ADL-004a.4b.1 | **Frozen local head `b87bb29195d370d5d5ef64174f88b3ea793c4be3`; six root-focused reflection tests and six Nat Claim tests, Astra and security exact-head reviews pass** | In an unsigned `ProofSide` after the exact base, prove Int constructor congruence, self-equality, soundness and completeness. The implementation restores `generate_nat_beq_spec_pair` and `generate_nat_beq_spec_claim` to module scope after an unpublished Nat+Int assembly nested the public APIs inside `writer_with_prefix`; existing external tests caught the missing exports. A review also found the expected-type test used six imports while its environment had seven files; this is corrected to the full seven-file prefix. The producer correctly imports its six preceding files. These corrections affect no merged source. This is proof-only: emit no Claim/CTE and make no G4, ADL-004a or G-M1 completion claim. |
| P1 / ADL-004a.4b.2 | **Frozen local head `be88f380496d0c22b9b05c9bc0470317e720dc48`; root-focused 3 tests, Astra independent math/digest/test review, and security review passed** | Finish the paired Int reflection proof/Claim. Bind it to the independently expected canonical CTE/digest and complete extended-base evidence, and recheck the required Nat goal against that extended base. The spec clarifies unsigned in-memory sign-off tests. Regenerate proofs/imports for the full prefix; no shorter certificate silently satisfies the longer base. This remains local preparation; the core PR's CI is pending. G4, full ADL-004a, G-M1 and any signature condition remain open until their criteria pass. |
| P1 / ADL-004a.5a | **PR #20437 exact head `8b46193387068b01557a22e800801a41282d956c`; root/security review passed; PR checks queued; local implementation authorized, publication waits for spec landing** | Specify the VER04/04d mapping: all Nat/Int `+`, `-`, `*`, and unary `-` return `Adl.Int`, including Nat/Nat; explicitly widen every Nat operand with `Int.ofNat`. Define `Adl.Int.subNatNat : Nat → Nat → Int` with four constructor equations; `Adl.Int.neg` with three; `Adl.Int.add` with four using `Pif.Nat.add` recursing on its second argument and `Adl.Int.subNatNat`; `Adl.Int.sub = Adl.Int.add` with negation; and internal `Adl.Nat.mul` with two equations recursing on its second argument, plus four signed multiplication cases using `Adl.Int.neg (Int.ofNat (...))` for mixed signs. Record a finite L1 layout with full-prefix imports: `[prelude, core, Nat, Int]`, then the single additive file, then the single multiplicative file. Preserve old bytes and exact role pins; a sign-off admits only its exact prefix. This is no permanent one-helper-per-file rule. Exhaustive equations and independently kernel-checked universal types can satisfy ADL-004a definitions/immediate lemmas; they do not discharge the algebraic laws deferred to ADL-008a. |
| P1 / ADL-004a.5b | **Frozen local head `f66b6c7f5906c5ea59c3405a2fb4578127001b65`; root/Astra/security passed; producer/tests remain at `bda52d6767cca03cd7b9c6536920592bfd42f6bc`; 52 full and 2 focused tests pass** | Implements signed difference `D` and `Int.neg` only, with seven independently kernel-checked universal constructor equations and negative-zero tests. A docs-only rebind does not change producer/tests. Preserve the specified initial L1 obligations and later additive L2/multiplicative L3; this does not add internal Nat multiplication or create/publish a stable partial arithmetic file. Local work follows the user's warehousing authorization, not a semantic waiver or release evidence. Keep source `ref_*` formulas unchanged; publication waits for #20437 and exact prefix parents. |
| P1 / ADL-004a.5c | **Integrated snapshot `b7842aef777cce8cc1ddedebb03ba17bffb38c29` on main `24099a73833ec3fcd71d0487411d5bce1621f0ad` plus approved `0a3c7552c09731ac51cf668cf03c645a79ba0840`; full boundary/corpus and scoped validation passed** | Finish all four `Int.add` and one `Int.sub` universal equations using reviewed `D`/neg helpers; move or reuse preparation helpers rather than copy them. Expose one complete additive generator/CLI and commit `adl-int-additive.pif` only after exact B4. Test independent expected types, ground cases, forged cases, footprints, printer, imports, drift and precise Go fixture routing. Old fixtures remain byte-identical; only the new additive file is added. This local assembly has no PR, publication, pins, signatures, ADL-008a algebra-law or G4 claim. |
| P1 / ADL-004a.5d | **Frozen local head `43e273a6926117cde3a9c528e82c1bda9bd7fa15`; root/Astra/security passed with 5 focused math and 8 CLI tests; full integration `6cb118df752d410e5d6d17bd45b68d269b4db94e` on main `09859800` passed** | Define internal `Nat.mul` equations and finish all four signed `Int.mul` cases with independently kernel-checked universal types; freeze one complete `adl-int-multiplicative.pif` with full-prefix imports. If the internal preparation exceeds about 400 meaningful lines, split prep before artifact freeze; do not emit a partial stable file. Next `.6a` is spec-first: append the eventual complete Nat+Int Boolean-order companion after B6 (`prelude/core/Nat/Int/add/mul`) and before unpublished list/fixed-family layers; do not insert missing helpers ahead of already published layers. Existing L1 labels record ownership, not retroactive placement, and longer chains require regenerated imports, E7 goals, aggregate and authorization. No partial artifact/CLI/pins/signature in `.6a`. Preserve existing bytes and signatures; this establishes definitions/immediate equations only, not ADL-008a algebraic laws or G4. |
| P1 / ADL-004a.6a | **Source `17cd7f9b` passed root/Astra/security; local integration `322a414ae1ea616bc6b1e70303a71c74d5f1cd40` passed all scoped checks; no order artifact/API/CLI** | Define `Nat.ble` by three constructor equations for `Eq Bool`, and `Nat.blt` as `ble (Succ m) n` with two reduction equations. These are six Nat `Eq Bool` types in the one complete eventual Nat+Int order companion appended after B6 (`prelude/core/Nat/Int/add/mul`), before unpublished list/fixed-family layers; no Nat-only artifact. Integration passed ADL/PIF/kernel, fmt/clippy, Go ADL/PIF/TLS + vet, sync, Warrant corpus (461 v1/1628 v2), 6 kernel-ceiling and 10 observer tests; six old PIF hashes are unchanged. This is local validated preparation, not an emitted order file or evidence category. No partial stable file, CLI, pins or signatures; no reflection, algebra-law, G4 or ADL-004a completion is inferred. |
| P1 / ADL-004a.6b | **Refreshed math baseline `63c0de801f7274f1950b681f00b8ca23572c3475`; exact-`322a414a` PIF-check/Go full tests pass; quick security review pending; no implementation** | Finish source comparison against the complete proof-loading warehouse, with inherited PIF conflicts resolved. Complete security review before writing the math spec. Preserve append-only placement after `.6a`; do not implement before the concrete spec is reviewed. No helper statement, artifact or G4/ADL-004a completion is claimed. |
| P1 / PIF-002b | **Merged PR #20402 exact head `3c0090ed3be9ca0c64a8dff2d1e477f84a8781c6`; merge `c278fbe1de2ba7c665c0e331a89737095ff212cf` verified on `main`** | Adds the `ProofSide` reader class and VER32 5.3 tests. This is not a G-M1 blocker; it is a prerequisite for PIF-003e. |
| P0 / PIF-LIMIT-001 | **Open PR #20458 exact head `0e73947e1f06b4f16ddce201e07d502a4094a390`; root/security passed, worker full suite plus root 16-chain and 2-budget checks passed; new CI pending** | Reader/kernel budgets reset per file or declaration while the environment and expression store persist across files, and there is no chain-wide byte/work cap. Sixty-three proof/claim files under the 65-file chain limit could carry about 4 GiB of unsigned wire input; this is a reasoned raw-input bound, not a measured memory peak. Adds a gate-owned cumulative raw-byte quota for `Proof` plus `Claim` files, defaulting to the former single-claim 64 MiB limit. Charge bytes before PIF decoding (and before I/O where feasible); exclude the signed base. This is gate policy, not PIF wire validity. Exact/reduced combined boundaries, including Claim, are covered; certificates cannot increase the quota. Guarded auto-merge is not claimed until its new PR checks and required gates pass. |
| P1 / PIF-LIMIT-002 | **Resource study remains open; no cap/containment claim** | Split measurement from policy. The bounded `PIF-LIMIT-002a` observations are implemented locally; cumulative-tick and worker/process policy remain unresolved under `PIF-LIMIT-002b`. The former single-claim amplification analysis predates proof-side files and does not cover the new chain multiplier. |
| P1 / PIF-LIMIT-002a | **Amended head `dc243b1870`; root/security passed; included in full local integration `cf67ec70`; not merged to `main`** | Test-only observations print stable text with exact unsigned bytes/files, per-role accepted declarations, environment/store counts and growth from base. `--nocapture` reports: base `0` unsigned files/bytes, `51` declarations/`1818` nodes; claim-only same-goal control `1`/`486`, growth `+1`/`+18`; one Proof file `2`/`989`, proof `1 file/2 declarations`, claim `1/1`, growth `+3`/`+20`; split Proof files `3`/`1508`, proof `2/2`, claim `1/1`, same growth. Claim-bearing samples share base `d1dfee…`, goal `10ee23…`, aggregate `20ae87…`; full digests differ. Equal one/split node counts were observed but are not asserted. Root focused observation/boundary tests, formatting, clippy and full `pif-check` suite pass. These counts are not heap, CPU, kernel-step or process-resource measurements; no cap/API/wire rule changed. |
| P2 / PIF-LIMIT-002b | **Pending** | Specify cumulative work/tick limits and worker/process policy separately after measurement. No invented limits or hard resource bound; this is not represented as solved by 002a. |
| P1 / PIF-INPUT-001 | **Open PR #20409 repair exact head `40c8d48ff47159c3fcd6579986c631ad2ccb7d91`; root/security passed full Go/vet, sync and 328-doc/209-case corpus checks; pushed with new CI pending** | Register the existing Rust PIF prelude consumer's committed external prelude fixture with repository-input routing and add focused positive/negative routing tests. The previous `427378a8` head conflicted after TLS merge `04574959`; the normal-merge repair is mergeable with guarded auto-merge enabled. This changes no PIF semantics or evidence rung. |
| P1 / PIF-INPUT-002 | **Observer integration complete in local snapshot `7ccf626247703d4eb27ed7199af7ed6fc8ba2081`; validated on main `4dc876bf` plus reviewed `918278ce`; no publication** | Both modes, kernel/ADL/PIF/Warrant grammar, 14-selector checks, CI-registry 20, boundary/corpus and Go checks passed; reader budget ≤593. This is completed validation, not a grammar differential or evidence-category upgrade. Local observer changes may proceed under existing authorization after their spec is reviewed; publication waits for required parent PRs and CI to land. This completed warehouse validation remains valid. P3 efficiency note: a wrong-size library prefix currently computes hashes before rejecting; CLI rejects first, so this is not a correctness issue. |
| P1 / PIF-003e.1 | **Merged PR #20438 exact head `41fb48412a101b72920fe5e39403a62c44a72508`; merge `2dbffa8103e493c97a630effadc226195ad9cbac` verified on main; required gates passed** | Adds proof-role/order control parsing and sign-off/allow-list refusal, and preserves the effective suffix of proof-side files. The executable loader continues to refuse with `ProofSideUnsupported` before resolving chain digests; proof-chain loading remains closed until PIF-003e.2 safety wiring and required gates land. |
| P1 / PIF-003e.2 | **Full-loader warehouse `42b5ae9240a7d73057b1e9fcaefdf6d5a4536e41`; normal merge of `ba005` + quota `0e73947e` + main `64594aae`; duplicate quota helpers deduped with lesson; full scoped suites pass; publication held for quota PR #20458** | PIF-check/full and focused proof-side, chain, error and CLI suites, fmt/clippy and lesson checks pass. This completed loader intentionally removes the early `ProofSideUnsupported` refusal only after quota, R-GOL-4, registry, base/full digest checks are integrated. Keep the public `main` guard until quota PR #20458 and the loader parents land with required CI; do not claim release enablement from this warehouse. |
| P1 / PIF-007 | **Differential harness absent; split into prep-only `.a` and implementation `.b`** | Existing reader unit-boundary tests are present, but no grammar-driven file-class differential evidence exists. Do not count unit tests or the prep slice as PIF-007 completion. |
| P1 / PIF-007a | **Open PR #20440 exact head `5632a8c5837d083a064ee5d142b989724d4d700f`; root/security review passed; 29 tests, clippy and fmt passed; PR checks queued** | The accepted preparation subset is limited to `nstr`, predefined `level 0`, `esort 0`/`econst []`, and empty-parameter axiom/def/theorem/opaque calls. Imports, other terms/levels, and goals are unsupported except for explicit ProofSide refusal. The earlier oracle `180c2ad` failed on parent-name indexing, wire-order/backreferences, expression index 0, class-name timing, Claim shape, canonical escapes, and unsupported inductive coverage; those review findings and profile-label issues were corrected in predecessor `ad114`. Enumerate remaining original PIF-007 coverage before expanding; this subset is not differential evidence or correctness evidence. |
| P1 / PIF-007b | **Original differential gate remains open; split full implementation from a spec-first observer seam** | The actual pre-dispatch observation capability and full coverage remain necessary: compare the independent grammar semantic layer's attempted kernel-call sequence and resulting environment against the reader across the entire original corpus, generated/mutated cases and file classes. Current final environments and `ReadReport` boundaries cannot prove attempted call sequence. The narrow 007a prep subset and reader unit tests are not correctness evidence. |
| P1 / PIF-007b.1 | **Open PR #20443 exact head `4320ace1c861be593d80d68f36aeeb11a544be80`; root/Astra/security reviews passed** | Specify the actual pre-dispatch reader-to-kernel observation seam before instrumentation. Observe borrowed `AddDeclaration`/`AddInductive` arguments and read-only `ExprStore` at the single forward-to-kernel path (currently `pif.rs` around lines 666/803), with a default-off dev-only observer and bounded synchronous comparison. Preserve normal verdict/final-environment equality and ordinary reader accounting (587/600 baseline) without raising the ceiling, relocating shared logic, or hiding TCB growth. On kernel rejection include the failing attempted call; reader refusal includes only prior attempts (prescan can yield zero). An inductive declaration is one ordered block call; derived recursors are final-environment effects; unsupported prim/quot yields no event. Spec acceptance covers failed attempt index 2, pre-dispatch class refusal, late trailer and inductive cases. No code, differential result, or evidence authority is claimed; full PIF-007b/PIF-007 stay open. |
| P1 / PIF-007b.2a | **Integrated local observer snapshot `7ccf626247703d4eb27ed7199af7ed6fc8ba2081`; root source read, Astra/security passed; 10 observer and 6 ceiling tests, full modes and 14 selector/20 registry checks passed** | A behavior-preserving cleanup reduced the reader from 587 to 582 lines with identical peek semantics; integrated reader budget is ≤593, under the unchanged 600 ceiling. The observer is default-off with exact typed pre-dispatch events and bounded diagnostic tests. This local warehouse has no PR/push. No complete grammar differential, correctness evidence, G4, or PIF-007 closure is claimed; #20443 remains the spec parent. Local observer work may proceed under existing authorization after its spec review; publication waits for required parent PRs and CI to land. |
| P1 / PIF-007b.2b | **Local implementation `2a67b250c050ce65703f7503be6d82214a517cee`; root/Astra/security passed, 7 root-focused tests passed; full warehouse integration into `322a414a` running** | Implements the reviewed spec comparison on existing six declaration golden source bytes, accepted Library/Reviewed inputs, typed ordered kernel attempts and complete Environment structure, with ordinary/observed report/verdict equality. Unsupported universe classification was corrected; unsupported cases remain inconclusive. Excludes invalid-prefix, Claim, ProofSide, inductive, polymorphism and broad oracle classes. Assembly uses the explicit main `04574959` + routing `40c8d48` baseline; no full integration result yet, and no refresh to `64594aae` until math-refresh review. This is a narrow local differential slice only, not PIF-007 completion or general correctness evidence. |
| P2 / build-tool compatibility (separate, unassigned) | **Deferred; no broad evaluator change in PIF-007b.2a** | The primary Go Starlark evaluator rejects package-local subscript mutations, while Target/extraction/GenerateCommands ignores structured commands; extending the shared macro alone would not run feature tests. A separate compatibility task should decide generic support or fail-closed rejection for unsupported command metadata. Do not broaden the evaluator as part of this observer slice. |
| P1 / ADL-020.1 | **Merged PR #20403 exact head `0a1cbc5bccc1e9593a0cbdea815a887c79a45fd1`; merge `80637d8771b3dbc918bd4b8941fcf39a0cb2592e` verified on `main`; all required checks green** | Adds the typed `Matches(modelResult, terminalStatus)` refinement relation, partial-encoding behavior, exact approved trap identity and quantification/terminal-status cases. It is a spec landing only: do not mark full ADL-020 or G-M2 implemented. |
| P1 / ADL-020.2 | **PR #20441 repair pushed at exact head `406c710892099743839b13f28ce02ef8f514ff5b`; root/security passed, new CI pending, guarded auto-merge remains enabled** | The normative certificate contract remains unchanged: repaired PR diff is only the VER33b contract, byte-identical to exact original content `12d369e4bf95d9240145bc60725ec3bc6fcc23cc`. It specifies `FnId`, closure, resources, live authorization, and WIR-only v1, while binding exact instantiated goals/base, same-base replay/rechecking, transitive assumption footprints, and refusal of cycles or foreign bases until specified. This is spec only and does not close ADL-020/G-M2. |
| P1 / ADL-020.3 | **Partial read-only census found prerequisite gaps; detailed slice paused for PR #20441 merge repair; no code assigned** | `pif-check` currently checks goal/base under its parser model but lacks VER32 §3.9 profile and cryptographic authentication. `claims.rs` checks claim, goal, base/full digests, kernel and axiom footprint, but has no ADL report v1. This is an implementation prerequisite census, not a new vulnerability or proof that a current auth service exists. |
| P1 / ADL-020.3a | **Standalone VER33c spec `28e346ad94c1610e7bd2dc1fe9531f774e6f001b` passed root/Astra; implementation authorized and active** | Specify strict diagnostics binding the independent required profile, full caller chain, actual `Loaded.files`, and exact rules `2LF`. This is diagnostic-only: no authorization/rule execution, cryptographic sign-off authentication, or certificate acceptance is implemented or claimed. |
| P1 / ADL-030 | **Ready; spec priority after ADL-020** | Write VER33a. Bind A3-source identity to canonical member paths and bytes, the export map, and build profiles/toolchain, all rooted at the same actual shipped-artifact tree. A digest of one source string alone is insufficient to establish whole-package identity. Specify the kernel interpreter, grammar-as-data boundary, whole-unit rules and refusal protocol. |
| P1 / ADL-003a → 003b → 003c | **Blocked on complete ADL-004a and ADL-001a; no waiver** | Start K0 elaboration only after full ADL-004a and ADL-001a, then pattern compilation/derived definitions, then goals-list emission. The read-only first-model census reorders supporting work but does not waive either prerequisite. |
| P1 / ADL-032 → ADL-033 → ADL-035 | **Blocked on ADL-030/032** | Specify and implement the lane-independent whole-unit/export/build-profile framework, then the Rust subset and its source link. ADL-033 must explicitly resolve exact assertion-site identity; the present lowering loses the reason text. |
| P1 / ADL-005a–c, ADL-008a/b → G-M1 | **Warrant model source merged; full proof pipeline not confirmed on inspected `main`** | ADL-002's model source and `realizes` entries are merged. The ADL prelude, elaborator/goals pipeline, and complete G-M1 proof chain are not on this base. The 2026-11-25 report of 89 checked goals and 1021/1021 vectors is a historical branch snapshot, not verified on `main`; do not infer that pipeline is merged or currently pending elsewhere. Implement missing prerequisites and gate conditions, then obtain any required owner signatures through their governing workflow. Fixture sign-off is not a cryptographic signature. |
| P1 / ADL-L01-a–e; later lanes | **Blocked on ADL-030/031** | Establish the Rust calibration lane first, then choose subsequent lanes from measured cost. Keep each lane's semantics, grammar, semantics file, lifter and toolchain differential as separate PR-sized rows; expand toward all 18 languages only as those rows close. |

**Merged receipts and current PRs:** PR #20399 backlog head `1264a0366e2215182b72b7c22fcc3ff30c9c9d86` merged by `8f771d2ac779c2968cfabdea2fed24089cec6757`; PR #20398 head `0574c63cce59456ec85d326da6296ef1324e48a3` merged by `4a1a74b9259c07614ae90f57de75db26c5bf2da8`. PR #20438 controls head `41fb48412a101b72920fe5e39403a62c44a72508` merged by `2dbffa8103e493c97a630effadc226195ad9cbac`; PR #20434 receipts head `fa05de03cf077b620fc3436833f6af2c3daad811` merged by `64594aae1d0b3c0144d9c6a0ddbca503b440301a`. Current backlog branch has normally merged `origin/main` at `64594aae`; the PR diff must remain limited to this authoritative shard.

**Open PR snapshot (2026-11-29; current main `64594aae`):** #20406 ADL-004a repair head `b557379f0c7d0746b438f8b997acd9ebe703541a` is pushed with CI pending after the original Windows TEMP-path failure; do not rerun, bypass or cancel the stale job. #20409 PIF-INPUT-001 repair head `40c8d48ff47159c3fcd6579986c631ad2ccb7d91` passed root/security, full Go/vet, sync and corpus locally; pushed with new CI pending and guarded auto-merge enabled. #20458 PIF-LIMIT-001 exact head `0e73947e1f06b4f16ddce201e07d502a4094a390` passed root/security and scoped tests, new CI pending. #20437 arithmetic spec head `8b46193387068b01557a22e800801a41282d956c` passed build checks; only its required CI gate remains pending and guarded auto-merge is enabled. #20440 PIF-007a and #20443 PIF-007b.1 remain open. #20441 ADL-020.2 repaired head `406c710892099743839b13f28ce02ef8f514ff5b` is pushed, root/security passed, new CI pending, guarded auto-merge enabled; diff is only the normative contract and byte-identical to original `12d369e4bf95d9240145bc60725ec3bc6fcc23cc`. Do not claim merge before CI and main verification. PR #20409's previous conflicting head is superseded; no stale check is cancelled or rerun.

**Active local work:** Nat-order `.6a` source `17cd7f9b` passed root/Astra/security review; integration `322a414ae1ea616bc6b1e70303a71c74d5f1cd40` passed ADL/PIF/kernel, fmt/clippy, Go ADL/PIF/TLS + vet, sync, Warrant corpus (461 v1/1628 v2), 6 kernel-ceiling and 10 observer tests; six old PIF hashes are unchanged and no order artifact/API/CLI was emitted. ADL-020.3a standalone VER33c spec `28e346ad94c1610e7bd2dc1fe9531f774e6f001b` passed root/Astra; strict diagnostics implementation is active without auth/rule execution or certificate acceptance. PIF-007b.2b implementation `2a67b250` passed root/Astra/security and 7 focused tests; full assembly into `322a414a` remains in progress on the `04574959` + `40c8d48` baseline, and a later `64594aae` refresh waits for math-refresh review; publication remains parent-gated. The certificate spec’s contract bytes are preserved.

**Merged
groundwork:** ADL-001a (#20063, `161228f3d9`), ADL-002/002b (#20180,
`dcd5b878df`), PIF prelude (#20078), PIF-check 3d (#20201), and KRN-002 slice 3a
(#20008) are on `main`. ADL-002 is the Warrant source model; it is not the ADL elaborator or the
G-M1 proof pipeline. WX-F #19912 is adjacent work, not an ADL/PIF implementation. No owner
signature or blocked release criterion is inferred from merged source or test-fixture evidence.
This is a prioritization snapshot during CI warehousing; the still-open PRs above remain unmerged.
The PIF-003e split is a safe sequencing choice: the
control/refusal slice can land while the executable remains explicitly closed; enabling loading
before all digest, claim-guard, report and CLI checks exist would leave a partially wired trust
boundary. Together the slices fit the current estimated 350–700-line change into reviewable
control and loader units without relaxing any existing rule.

## M0. Spec and decisions

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-000 | VER33 round 1 revision merged; second adversarial review answered; owner answers to VER33 section 12 | review answered |
| P1 / ADL-020.1 | **VER33b ABI/refinement slice, merged PR #20403**: ADL-WIR encoding, typed `Matches(modelResult, terminalStatus)`, partial encoding semantics, exact approved trap-site identity and `panic_messages`, `Refines`/`Equiv` with witnesses and source-domain quantification; spec only. Reject unrepresentable successful values, stuck/running/fuel-exhausted executions; do not accept merely similar traps. The current `warrant-ir` lowering erases the `assert!` reason to `assertion failed`; preserve identity in the specification and tests. Exact PR head `0a1cbc5bccc1e9593a0cbdea815a887c79a45fd1`, verified merge `80637d8771b3dbc918bd4b8941fcf39a0cb2592e` on `main`; all required checks passed. This does not implement full ADL-020 or G-M2. | after ADL-000 |
| P1 / ADL-020.2 | **PR #20441 repair pushed at exact head `406c710892099743839b13f28ce02ef8f514ff5b`; root/security passed, new CI pending, guarded auto-merge remains enabled** | The normative certificate contract remains unchanged: repaired PR diff is only the VER33b contract, byte-identical to exact original content `12d369e4bf95d9240145bc60725ec3bc6fcc23cc`. It specifies `FnId`, closure, resources, live authorization, and WIR-only v1, while binding exact instantiated goals/base, same-base replay/rechecking, transitive assumption footprints, and refusal of cycles or foreign bases until specified. This is spec only and does not close ADL-020/G-M2. |
| P1 / ADL-030 | **Write VER33a**: lifter interface, subset registry, **decide the single kernel-side grammar interpreter** (finding 31), export map, whole-unit and opaque-item rules, build-profile rule, refusal protocol. A3-source package identity must bind canonical member paths and bytes, export map, and build profiles/toolchain to the same actual shipped-artifact root; one source-string digest cannot establish whole-package identity. | after ADL-000 and ADL-020.1 review findings |

## M1. Profile and the gate models (A2 preparation; unblocks G-M1)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-001a | Warrant **`profile algorithm` header and `realizes` binding-schema field**: tokens and grammar changes, drift tests, checker diagnostics, positive and negative corpus. **Merged #20063 (`161228f3d9`).** | after ADL-000 |
| P2 / ADL-001b | **`measure` recursion and `Nat` peeling**: syntax and checker; the evaluator **refuses `measure` models** (VER33 4.1) | after ADL-001a, WX-R1 (VER04s) |
| P2 / ADL-001c | **`fold` over `range` admitted in the profile** (totality rule) | after ADL-001a, WX-D2 (VER04k) |
| P1 / ADL-002 | **`code/specs/logic-gates-model.warrant`**: the 11 gates over `Int`, `ref_g`, the 26 LG02 claims as model claims **under LG02's names, stated over `Bool`, plus separate `<name>_over_int` and `<name>_matches_ref` claims (naming decided 2026-11-24)**, guard `to_bit = None`, **`Pif.GateError` declared once in this model file, not in a prelude**, oracle-versus-LG02 guard. **Merged #20180 (`dcd5b878df`).** | after ADL-001a |
| P1 / ADL-002b | **`realizes` entries** for the 11 gate `op`s in the Rust binding file (embedding `int-by-value`, declared `panic_messages`). **Merged with #20180 (`dcd5b878df`).** | after ADL-002 |
| P1 / ADL-004a | **ADL prelude layer `adl.core`** (**`Adl.ite.{u} alpha c t e`** with the result type explicit, **`Adl.Int.{beq, le, lt}`** (no `Int.ble`/`blt`), **`Adl.Nat.{beq, ble, blt}`**, `>`/`>=` as `lt`/`le` with swapped arguments, `Adl.foldRange`, **`Adl.Option.isSome`**, `Option`/`Pif.Result` helpers, `beq` combinators; `↔` is emitted as an `And` of both directions, the PIF prelude having no `Iff`) with the specification lemmas it can prove at once; **deferred to ADL-008a**: `Int` order against add, add commutative and associative, `sub a a = 0`, `Nat.sub` against add, `beq_spec` for `Option`, `Result`, `Prod`; generator, allow-list entry | after PIF-004, KRN-002 slice 3a |
| P2 / ADL-004b | **Layer `adl.list`**, appended (never an edit of `adl.core`), with lemmas | after ADL-004a |

## M2. Elaborator and the evidence for its meaning (A2)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-003a | **Elaborator crate, non-recursive K0**: types, literals, `if`, flat `match`, calls; deterministic naming (`Pif.*`/`Adl.*`); model-file emission; printer round-trip hook (`tcb.pif.printer`); this is **PIF-017's first slice** | after complete ADL-004a and ADL-001a |
| P1 / ADL-003b | **Pattern compilation and derived definitions**: final `_` expansion, refusals of nested/tuple/literal patterns, derived `beq_T`, records via `T.rec` | after ADL-003a |
| P1 / ADL-003c | **Goals-list emitter**: claims to goals, hypotheses, `Eq T` for a top-level `==`, claim ids in VER32's charset, the generated lines of 5.10 as stubs | after ADL-003b |
| P1 / ADL-005a | **Independent value encoder** (a separate crate, sharing no code with the elaborator) and the **vector-to-`Eq`-theorem generator** | after ADL-003a |
| P1 / ADL-005b | **Per-function coverage gate**, maximum skip ratio, claim-instance checks (hypothesis, `=>`, quantifier) | after ADL-005a, ADL-003c |
| P1 / ADL-005c | **Mutation corpora**: elaborator mutants (swap `ite`, drop arm, reorder constructors) and goal-level mutants (drop or add hypothesis, swap sides) | after ADL-005b |
| P2 / ADL-005d | **Second independent elaborator**, written without reading the first; agreement on model-file and goals-list bytes (VER33 5.8 (1)) | after ADL-003c |
| P2 / ADL-005e | **Evaluator runs `measure` models under its meter for the differential only** (never for A0/A1 generation), so `elaboration-faithful` has vectors for them (VER33 4.1, 5.8) | after ADL-005a, ADL-001b |
| P1 / ADL-008a | **Redesigned 2026-11-25 (derive, don't detect; VER33 5.10, Fable design review); implementation pending.** **Mandatory lemmas as gate conditions**: `beq_spec`, helper specification lemmas, exact-rejection goals (VER33 5.10), **including the lemmas ADL-004a deferred** (`Int` order against add, add commutative and associative, `sub a a = 0`, `Nat.sub` against add, `beq_spec` for `Option`, `Result`, `Prod`) | after ADL-003c, ADL-004a |
| P1 / ADL-008b | **Redesigned 2026-11-25; implementation pending.** The witnesses are now `(Π Γ. False) → False` per claim with a binder, outcome witnesses per `Result` model, and a run witness (VER33 5.10). **Non-vacuity witnesses as gate conditions**: generator for the witness lines (domain witness, one per outcome, one concrete run) | after ADL-008a |
| P1 / G-M1 | VER32's gate model proofs, with the ADL model file and goals list; signature conditions: ADL-005a to ADL-005c, ADL-008a and ADL-008b pass | after ADL-002, ADL-002b, ADL-003c, ADL-005c, ADL-008a, ADL-008b, VER32 PIF-006, PIF-020 **The Warrant model source is merged; full G-M1 proof pipeline is not confirmed on inspected `main`.** The historical 2026-11-25 note reported a kernel-checked run with test-fixture sign-off and 1021/1021 vectors, but that branch snapshot is not verified here. The ADL prelude, elaborator/goals pipeline and proof chain are not on this base. Do not label them merged or assume their current implementation status elsewhere. Any eventual fixture sign-off is not a cryptographic signature; required gate conditions and owner signatures remain release criteria. |
| P2 / ADL-008d | **`rejects P with E` as a Warrant source construct** that elaborates to the single `<module>.contract.<f>.<n>` goal `P x ↔ f x = Err E`; until it lands the gate's exact-rejection check is a lint (VER33 5.10) | after ADL-008a, ADL-008b (the gate redesign) |
| P2 / ADL-008e | **Totality as gate conditions**: `<f>.total` and `<f>.mono` for every transitively used `measure` model in the instantiated proof dependency closure (VER33 5.5); bind the exact obligations and assumptions, refuse missing/cyclic dependencies. These were moved out of 5.10's gate list by the redesign | after ADL-008a, ADL-008b |

## M3. Registration, the gate and the package-claim rule

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-006a | **VER13 registration**: the ids of VER33 9.1 with bucket entries (owner signs the bucket file), with VER32 PIF-016a **and PIF-016d**; **includes `tcb.vcgen.claim-faithful`** (the claim-to-VC generator, owned by ADL-013) **and `tcb.drat.checker-correct` while the DRAT route lasts** | with G-M1 **Drafted 2026-11-25, pending owner signature.** The ids VER33 9.1 marks new that G-M1 opens or relies on are proposed in `code/assumptions/catalogue-v2.proposed.json` and `buckets-v2.proposed.json` (with PIF-016a; `gates.model.faithful` is the instantiation of `<pkg>.model.faithful`, so `logic_gates.model.faithful` is not registered; `tcb.vcgen.claim-faithful` and `adl.wir-abi.faithful` included). **The owner signs `buckets-v1.json` revision 2.** The per-lane and A3 ids wait for G-M2 (PIF-016b). |
| P1 / ADL-006b | **VER31 amendments**: model-theorem category and link status (with PIF-020), the §6.2 cap on lane packages, `solver-attested` evidence kind (**cites VER34 CVM-170b, which owns the amendment text**: `pif:sha256:` scheme, `solver-attested` capped at `tested`, the DRAT certificate record), A-rung computation | after ADL-000 **Drafted 2026-11-25, pending owner signature.** Written as proposed text in VER31 section 13.4 to 13.6: the section 6.2 cap lifted per claim by computation, the A-rung computation with "A2 is never rendered as proved", and `solver-attested` **cited** (not copied) from CVM-170b, as this row says. Not in force until the owner signs VER31 section 13; ADL-006c1 to c3 (gate code) wait for it. |
| P1 / ADL-006c1 | **Gate change: A-rung field**, computed by the gate (never declared) and printed beside the VER31 rung | after ADL-006b |
| P1 / ADL-006c2 | **Gate change: link status** with the **domain actually quantified** and the whole-unit marker (A3-source only) | after ADL-006c1 |
| P1 / ADL-006c3 | **Gate change: A2 is never rendered as a package-level word containing "proved"** | after ADL-006c1 |
| P1 / ADL-007 | **Package-claim goal rule (owns this gate change)**: the gate elaborates each package claim over `U8` into its own goal over `Int` with range hypotheses (K0, up to 255; only binders, in-range literals, comparisons and canonical helpers; `exists` takes the range as a conjunct; fixed-width arithmetic refused) and the signed goals-list line; the claim rises only with `Equiv` for every `op` it mentions | after ADL-003c, ADL-006c1 |
| P2 / ADL-009 | **Totality goals and the fuel-footprint gate rule (owns this gate change)** for measure-defined constants (`gen.<f>.total`, `.mono`); the corpus is **hand-written PIF** (fuel definitions written by hand), because the fuel elaboration is ADL-051, which comes later; the counterexample `g(n) = g(n)` is a case | after ADL-003c, ADL-001b, PIF-018 |

## M4. Solver-backed testing (A1)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-010 | **Boundary-vector generation** from input contracts and preconditions into portable vectors (`tested`): extremum search, `c +- 1`, length limits | after CVM-020 to CVM-023 (min/max, seeded determinism), ADL-001a (**no certificate prerequisite**: boundary vectors are `tested`, so CVM-170a/170b and CVM-173 are not cited here) |
| P1 / ADL-011 | **Regression-example store in the corpus** (not the `.warrant` file) and the counterexample-confirmation loop (evaluate model and code; non-reproducing model is a solver defect) | after ADL-010 |
| P1 / ADL-012a | **WIR-to-SMT encoder, scalars**: Bool and fixed-width scalars for the Rust WIR subset; differential-checked against the evaluator | after VER34 CVM-M1 (certified QF_BV), CVM-173, `warrant-ir` `sym.rs`; **registers the encoder's ids** (`tcb.symexec.engine-correct`, `tcb.bitblast.encoding-correct`: bucket entries and owner) with ADL-006a |
| P2 / ADL-012b | **WIR-to-SMT encoder, arrays plus a length** (VER33 6.3) | after ADL-012a, VER34 CVM-M2 (arrays); **extends the encoder's id entries to arrays plus a length** |
| P1 / ADL-013 | **Claim-to-VC generator**: the bounded statement with `k` in the VC text, per-type `k` (bit length, element count, node count), the **non-vacuity check** (constraints without the negated goal are SAT, model confirmed) | after ADL-012a, VER34 CVM-170b (the record that binds the VC digest and `k`); **owns `tcb.vcgen.claim-faithful`**, registered by ADL-006a |
| P2 / ADL-014 | **Bounded model-versus-code driver**: `drat:` certificate path, the two `tcb.*` ids, `bounded(k)` for the Rust lane only | after ADL-013, **CVM-170a (the `pif:` path), CVM-170b (record and amendment) and CVM-173**; arrays need ADL-012b |
| P2 / ADL-015 | **VC discharge for A2/A3 goals**: bit-level obligations as certificates reconstructed into PIF | after **CVM-170a, CVM-170b**, CVM-173, KRN-009 |

## M5. ABI, refinement and the A3-WIR link for Rust (G-M2)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-021 | **`adl.wir-abi` file**: total `outcome`, `enc` as a partial function, reason tags from `panic_messages`; signed (`adl.wir-abi.faithful`) | after ADL-020, PIF-019 |
| P1 / ADL-022 | **`Refines`/`Equiv` goal templates with witnesses**; `Dom(h)` read from source parameter types | after ADL-021 |
| P2 / ADL-023 | **Certificate format and checker glue** | after ADL-022 |
| P1 / ADL-032 | **Lane-independent whole-unit, export-map and build-profile framework** (VER33a) | after ADL-030. **Note (ADL-001a security review):** the lifter confirms every `panic_messages` template against a literal panic message in the lane source (the long-term form of VER33 R5; the schema's anchor rule and denylist are only a backstop) |
| P1 / ADL-033 | **Rust subset additions for `logic-gates`**: `&str` parameter, format-string `assert!`, `and_n(&[u8])` walled off or admitted; export map for the crate. **Note (ADL-001a security review):** the format-string `assert!` messages are the templates the binding lists; the lifter checks each against the literal in source. **Follow-up from 2026-11-29 review:** source-site identity must survive lowering as an exact approved trap site; current `lower.rs` collapses reasons, so this row depends on ADL-020's identity semantics and cannot claim the trap link until fixed. | after ADL-032, VER25a, ADL-020 |
| P1 / G-M2 | VER32's Rust gates lifted at WIR level (A3-WIR); scope per VER32 Q2, **decided: option D** (all 11 gates, after G-M2-D); `Dom(h)` is `u8` from source | after G-M1, ADL-022, ADL-033, PIF-019 |

## M6. Generated code (A4)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-040 | **Backend framework**: style-profile format, provenance header, CI **regenerate-and-diff** check | after ADL-003c |
| P1 / ADL-041 | **Rust style profile and backend** for K0 scalar models | after ADL-040 |
| P1 / ADL-042 | **`rust/logic-gates-adl` package** and the full-domain differential against the hand-written lane | after ADL-041 |
| P1 / G-M4 | One lane per PR in the order of VER33 8.4: style-profile review, backend, package with the LG02 corpus tests (rung `tested`); **a row per lane, listed under Per-lane rows below** | after ADL-042 |
| P2 / ADL-044 | **Sabotage corpus** for backends and certificates: wrong output must fail the reverse check | after G-M2, ADL-041 |
| P2 / ADL-045 | **Round trip, Rust, A3-WIR**: lift the generated Rust back; trades `rust.backend.code-link` for `wir.lowering.faithful` | after ADL-042, G-M2 |
| P2 / ADL-046 | **WIR compiler, K0 straight-line (optional)**: scalar and `Option`/`Result` models; certificate emitter; cross-check oracle | after ADL-021, ADL-003c |
| P2 / ADL-047 | **Loop templates T1 and T2 (optional)** with derived invariants | after ADL-046, KRN-012 |

## M7. Recursive algorithms, adders (A2, A3)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P2 / ADL-050 | **Primitive-recursion elaboration** on direct fields | after ADL-003b, WX-R1 |
| P2 / ADL-051 | **Fuel elaboration for `measure` models** (`Option`-returning `f_fuel`) | after ADL-050, ADL-009 |
| P2 / G-M3a | Adders at the model level in the profile, for every width | after ADL-050, PIF-018 |
| P2 / G-M3b | Adder code level (generated, then lifted) | after G-M2, ADL-047, KRN-012 |

## M8. A3-source and per-lane lifters (all depend on K1; PIF-009 stays listed until ADL-030 decides whether the lane semantics need `Init`)

| Priority / ID | Work | Prerequisite and acceptance |
|---|---|---|
| P1 / ADL-031 | **The one kernel-side grammar interpreter**, as kernel definitions, reviewed once; lane grammars as data; measured on Rust | after ADL-030, KRN-002 slice 4 (VER32 section 11, P1: literals, quotient package, `prim` validation; needed by PIF-009), PIF-009 (kept conservatively; K1 itself needs no `Init`, ADL-030 decides) |
| P2 / ADL-035 | **A3-source for Rust**: goal restated over the source text and the Rust semantics (VER25c) | after ADL-031, KRN-016 |
| P3 / ADL-060a | **K1 elaboration** (split 2026-11-24 from ADL-060): `lits`, **native `Adl`/`Pif` fixed-width words**, `Vec`, bytes; layer `adl.fixed` appended; **no `Init`**; the word representation of VER32 PIF-019 | after KRN-002 slice 4, PIF-019, ADL-004b |
| P3 / ADL-060b | **The `Init` tier** (named K2 in VER33 4.2), for the **Lean escape hatch only** (VER33 6.2): Lean's `Init` in the base chain (the model is re-elaborated and re-signed), or PIF-010's PIF-to-Lean import with a closure check; **no third bridge** between K1 words and `Init`'s `BitVec` on the main path | after PIF-009, ADL-060a |
| P3 / ADL-061 (placeholder, not a leaf: to be split when scheduled) | Later profiles: floats (needs a kernel IEEE model), stateful objects (VER04m), opaque types (VER04n). **Expanded end-goal follow-up, not current capability:** specify program state/effects, initial and reachable states, post-state, return relation, frames, and rollback; composable contract rules must state and preserve exact transitive assumptions. Decompose this with algorithm/data-structure support and CWE-linked checkable evidence only after the pure algorithm path and composition dependencies (ADL-047, ADL-050/051, G-M3a/b) are measured. | after VER04p FL1, VER04m S1 and the cited composition prerequisites |

### Per-lane rows (lifters and backends)

Rows marked *P3 placeholder* group several lanes and are **not leaves**: each lane in them is split into its own five rows when scheduled.

**Lifter rows**: for each lane, **five PRs**, each one PR-sized: (a) the lane's subset
semantics spec (VER25c style); (b) the lane's grammar as data plus an instance in the kernel
interpreter (ADL-031); (c) the semantics file in `warrant-lib`; (d) the lifter; (e) the
differential harness against the real toolchain (version pin, build-profile matrix). Row ids
`ADL-L<nn>-a` to `-e`. **The second lane is chosen after KRN-015/016 report measured cost and
K1 is scheduled**; the order below is the recommendation, not a commitment. Every row depends
on ADL-031.

| Lane id | Lane | Target | Notes |
|---|---|---|---|
| ADL-L01 | Rust (A3-source) | WIR | the calibration; with ADL-035 |
| ADL-L02 | to be decided: Go or OCaml | WIR or direct | after the measurement |
| ADL-L03 (P3 placeholder, not a leaf) | the other of Go/OCaml; then F#, Haskell | direct for the functional lanes | |
| ADL-L04 | Java | WIR | its own integer semantics |
| ADL-L05 | Kotlin | WIR | **not** shared with Java |
| ADL-L06 | C# | WIR | **not** shared with Java |
| ADL-L07 (P3 placeholder, not a leaf) | Swift, Dart | WIR | |
| ADL-L08 (P3 placeholder, not a leaf) | C, C++ | WIR | undefined behaviour and memory |
| ADL-L09 (P3 placeholder, not a leaf) | TypeScript, Python, Ruby, Lua, Perl, Elixir | WIR | dynamic lanes are last; A0/A1 is an intermediate current limit, not the all-18-lane roadmap end state |

**Backend rows (G-M4)**: for each lane, **three PRs**: (a) the style profile and its review;
(b) the backend for the 11 gates; (c) the package with the LG02 corpus tests and the
regenerate-and-diff CI entry. Row ids `G-M4-<lane>-a` to `-c`, in the order of VER33 8.4. C and
C++ have no gates package today, so their generated code is the lane (VER33 7.5).

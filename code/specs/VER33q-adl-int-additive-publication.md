# VER33q — ADL-004a.5b/.5c signed Int additive layer

**Status:** implementation and publication contract for the bounded additive stages only. This specification adds no PIF
file, role pin, signature, authorization, or algebraic-law evidence.

**Parent:** [VER33](VER33-warrant-algorithm-definition-language.md) §§5.2, 5.4, 5.10;
[VER32](VER32-proof-interchange-format.md) §§3.7, 5.3, 8.3. The arithmetic meanings and immediate constructor equations
below are those already specified in VER33 §5.4. This document divides their implementation from the later atomic
fixture publication.

## 1. Ordered prefix and byte ownership

The complete predecessor prefix, B4, is exactly:

```text
prelude.pif, adl-core.pif, adl-nat.pif, adl-int.pif
```

The single eventual additive file, `adl-int-additive.pif`, imports the SHA-256 digest of each of those four exact byte
strings in that order. It does not import a proof-side file. Its append makes a five-file B5 prefix. The four B4 files
remain byte-for-byte unchanged.

The docs-only contract may land independently. `.5b` and `.5c` local preparation may use the reviewed B4 candidate.
Under the standalone route, publish their source slices only after Core, Nat, and Int are on main and checks are rerun
against refreshed B4. Under [VER33s](VER33s-adl-complete-prefix-delivery.md), separately attributable `.5b` and `.5c`
source commits may instead be included in the selected contiguous missing suffix in one fresh-main
PR after Core is verified on main; rerun the tests at each owning content commit and on the final PR tree. Four caller-supplied nonempty buffers are hashed in order;
hash binding does not establish B4 membership or authorization. A reordered prefix may be hashed, but the ordinary
reader must reject it at the intended B4 import boundary. The PR is the landing boundary, not a substitute for the
reviewable source-commit boundaries.

No intermediate PIF for `subNatNat` and `neg` is stable or releasable. Neither the `.5b` tests nor the `.5c` in-memory
candidate are an admitted prelude member. Only the later publication stage in §4 commits the complete B5 file.

## 2. Stage A1 — `.5b` test-only preparation

In the same private writer module that will emit the complete additive file, add `Adl.Int.subNatNat` (`D`) and
`Adl.Int.neg` with their seven immediate equations. In A1, this code is compiled only for tests; it creates no public
producer API and changes no normal dependency. Do not copy the helpers into a second test implementation: the later A2
generator must call these exact builders.

The A1 declaration sequence is exactly:

1. `Adl.Int.subNatNat`
2. `Adl.Int.subNatNat_zero_zero`
3. `Adl.Int.subNatNat_zero_succ`
4. `Adl.Int.subNatNat_succ_zero`
5. `Adl.Int.subNatNat_succ_succ`
6. `Adl.Int.neg`
7. `Adl.Int.neg_ofNat_zero`
8. `Adl.Int.neg_ofNat_succ`
9. `Adl.Int.neg_negSucc`

Their types and meanings are the §5.4 equations: `D : Nat → Nat → Int`, with the four zero/successor cases, and `neg :
Int → Int`, fixing positive zero, positive successors, and negative successors. Independently build each full definition
type and each of the seven theorem types; do not take expected types from writer declarations, output text, or an
interned environment.

The test must generate an ephemeral file with the exact B4 import list, read it after B4 through the ordinary PIF reader
and kernel, check the actual declaration order/kinds, require no goals, and run the reviewed-file printer check. Every
definition and theorem has an empty assumption footprint. A separate ephemeral ProofSide type-check file imports all
four B4 files and the generated candidate, in order; it independently states the seven expected types and applies the
corresponding constants. It is not a shorter-prefix check or part of the signed base.

Ground reductions include `D 0 0 = Int.ofNat 0`, `D 1 2 = Int.negSucc 0`, and `neg (Int.ofNat 0) = Int.ofNat 0`. A well-
formed forged `D 0 (Nat.succ n)` equation with the wrong Int result must fail specifically with kernel `TypeMismatch`;
parse/import failures do not satisfy this negative control.

## 3. Stage A2 — `.5c` complete in-memory generator

After A1 passes review, enable the same private builders in production and add only this new public API:

```rust
generate_int_additive(base_prefix: &[&[u8]]) -> Result<String, LayerInputError>
```

It emits the complete 16-declaration candidate: the nine A1 declarations, followed by `Adl.Int.add`, its four immediate
equations, `Adl.Int.sub`, and `Adl.Int.sub_eq_add_neg`. The add equations are the four §5.4 signed constructor cases;
the sub equation states `Adl.Int.sub x y = Adl.Int.add x (Adl.Int.neg y)`. The complete ordered names are:

```text
Adl.Int.subNatNat
Adl.Int.subNatNat_zero_zero
Adl.Int.subNatNat_zero_succ
Adl.Int.subNatNat_succ_zero
Adl.Int.subNatNat_succ_succ
Adl.Int.neg
Adl.Int.neg_ofNat_zero
Adl.Int.neg_ofNat_succ
Adl.Int.neg_negSucc
Adl.Int.add
Adl.Int.add_ofNat_ofNat
Adl.Int.add_ofNat_negSucc
Adl.Int.add_negSucc_ofNat
Adl.Int.add_negSucc_negSucc
Adl.Int.sub
Adl.Int.sub_eq_add_neg
```

The prefix validator preserves this exact error precedence: zero inputs return `MissingBasePrefix`; more than 64 return
`TooManyImports`; otherwise the first empty input returns `EmptyPrefixFile { index }`; otherwise a count other than four
returns `WrongArithmeticPrefixLength { count, expected: 4 }`. Complete all these checks before constructing a writer,
hashing prefix bytes, or writing imports; a rejected call emits no candidate text. Preserve the existing generic
`generate_int` one-to-64 prefix API and its errors. The API hashes opaque bytes but does not establish B4 membership or
authorization; add no other public helpers.

Extend the same test module to require deterministic API output and the known SHA-256 answer
`2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee`. Independently build all four definition types and
all twelve theorem types. The actual B5 reader must accept exactly the ordered 16 declarations with their expected
kinds, no extra declarations, axioms, or goals; all 16 footprints are empty, and the reviewed-file printer accepts the
candidate. The independent ProofSide type-check imports every B4 file and the complete candidate. All twelve equations
are `Eq Int`; retain the closed `Int.ofNat Nat.zero` cases specified in §5.4 rather than treating `Nat.zero` as an Int
term or introducing another zero encoding.

Add B5 ground probes for the four `Int.add` constructor cases and the `Int.sub` equation, including `1 + -2 = -1`, `-1 +
1 = 0`, `-1 + -2 = -3`, and `1 - 2 = -1`, alongside the A1 difference/negation probes. Include separate well-formed
wrong-result forgeries for a `D` equation and an `Int.add` equation; each must be refused as kernel `TypeMismatch`, not
merely fail parsing or import validation. Test zero, over-64, empty, three-input, and five-input prefixes in the
specified precedence. Four nonempty inputs in a different order may be hashed, but reading against B4 must refuse their
imports.

A2 remains a local generator candidate: no committed fixture, CLI mode, Go input route, role pin, signature, or base
admission is part of A2. Keep normal dependencies limited to the existing PIF writer and SHA-256 crates; the reader,
kernel, printer, and independent expected-type machinery stay in development tests.

## 4. Stage B — atomic fixture and consumer publication

Only after A2 has passed review and the exact earlier B4 bytes are available, publish the candidate as one atomic
fixture/CLI/consumer-route change. The standalone route requires refreshed B4 on main. Under VER33s, B4 may instead be
an earlier owned-content commit in the selected contiguous suffix in one fresh-main PR. Run each
suite at the commit introducing its content and rerun all applicable checks at the final PR head:

1. Commit `code/specs/data/pif/adl-int-additive.pif` as the exact API output.
It has 258 lines, the complete B4 imports, and the SHA-256 answer above. Assert every B4 file remains byte-identical
and that the fixture equals fresh API output byte-for-byte.
2. Add the CLI form
`adl-prelude --int-additive <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif>`. It reads exactly four bounded
input files in order and emits bytes identical to the API and fixture. Wrong argument counts are rejected before opening
paths; preserve existing `--nat`, `--int`, and legacy one-path behavior, including explicit `./--int-additive` paths.
Reserve only the exact bare `--int-additive` token before legacy one-path fallback, even if a valid file with that name
exists in the current directory. Test that `./--int-additive` remains a legacy path and that unknown or unshipped future
mode names remain legacy one-path inputs at this stage. When a later stage ships a mode, replace that token's legacy
positive with the shipped mode's success and arity controls.
3. Add the fifth literal external-input path
`code/specs/data/pif/adl-int-additive.pif` for `rust/adl-prelude` in the Go repository-input registry. Test the literal
path independently of the production route table, exact consumer selection, language filtering, missing-consumer
failure, fallback hash inputs, Kiln export, and lookalike-path refusal.

Run A1 helper checks at the content commit introducing those helpers, A2 generator checks over exact B4 at the commit
introducing the complete producer, and fixture/CLI/consumer checks in the atomic B publication commit. That fixture
publication runs the actual binary in a private temporary directory, proves byte equality and the known digest, tests
named-file collisions and invalid arities before file access, and preserves prior fixture hashes. Run reader/kernel/printer/type/footprint/ground/forgery
checks for the candidate at the commit introducing that candidate; rerun all applicable checks over the complete available
prefix at the final PR head. Do not require later helper or fixture checks at an earlier commit where that content is
absent. B5 is one physical file after the complete prefix; no partial arithmetic file is admitted.
This work proves definitions and immediate equations only. The algebraic laws deferred to ADL-008a
and G4, plus any allow-list entry or signature, remain separate work.

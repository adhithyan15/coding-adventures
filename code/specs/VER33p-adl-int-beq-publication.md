# VER33p — ADL-004a.4a Int equality publication contract

**Status:** implementation-planning contract; no implementation or PIF artifact is added here.

**Parent:** [VER33](VER33-warrant-algorithm-definition-language.md) §5.2 and §5.4;
[VER32](VER32-proof-interchange-format.md) §§3.7, 5.3 and 8.3. The Int definition and its four
immediate constructor equations were accepted in the ADL-004a.4a specification
change. This document splits their producer checks from stable fixture publication.

## 1. Scope and placement

The planned third physical member of the initial, incomplete L1 sequence is
`code/specs/data/pif/adl-int.pif`. Its intended ordered base is B3:

```text
prelude.pif, adl-core.pif, adl-nat.pif
```

The reviewed local candidates for `adl-core.pif` and `adl-nat.pif` are the B3
inputs. This contract adds neither those files nor the candidate Int output and
admits no prefix. The local producer imports the SHA-256 digests of all three
preceding B3 byte strings, in order, as required by VER32 E2. For standalone
publication, repeat producer checks after B3 is refreshed from its landed Core
and Nat parents. Under VER33s, Core is verified on main and the selected
reviewed Nat predecessor may instead be an earlier owned-content commit in the
same PR; check B3 at its introducing commit and again at the final PR head. The
file follows `adl-nat.pif`; it does not insert a missing helper before an
existing member or alter the later additive/multiplicative layout in VER33 §5.2.
Including this candidate makes B4.

This is one definition file with its mandatory immediate equations, not an
Int proof or a claim that the complete L1 inventory is present. Universal
`Adl.Int.beq_spec`, signed-base admission, model authorization and G4 remain
separate.

## 2. Definition and equations

The only definition is the monomorphic
`Adl.Int.beq : Int → Int → Bool`. It uses nested `Int.rec.{1}`. For each
constructor argument, `Int.ofNat n` represents the nonnegative constructor and
`Int.negSucc n` the negative constructor. Equal constructor tags delegate to
`Adl.Nat.beq` on their `Nat` payloads; different tags return `Bool.false`.
The exact named theorem inventory is:

| Declaration | Independently checked statement |
|---|---|
| `Adl.Int.beq_ofNat_ofNat` | `∀ n m : Nat, Eq Bool (Adl.Int.beq (Int.ofNat n) (Int.ofNat m)) (Adl.Nat.beq n m)` |
| `Adl.Int.beq_ofNat_negSucc` | `∀ n m : Nat, Eq Bool (Adl.Int.beq (Int.ofNat n) (Int.negSucc m)) Bool.false` |
| `Adl.Int.beq_negSucc_ofNat` | `∀ n m : Nat, Eq Bool (Adl.Int.beq (Int.negSucc n) (Int.ofNat m)) Bool.false` |
| `Adl.Int.beq_negSucc_negSucc` | `∀ n m : Nat, Eq Bool (Adl.Int.beq (Int.negSucc n) (Int.negSucc m)) (Adl.Nat.beq n m)` |

Each theorem is proved by `Eq.refl.{1}` after the corresponding two
`Int.rec.{1}` reductions. The file has exactly these five declarations: the
definition and four theorem declarations. It adds no axiom, goal, proof-side
import or extra helper. The equations establish the constructor reductions;
they do not establish the universal reflection theorem.

## 3. Producer contract

The retained public producer signature is:

```rust
generate_int(base_prefix: &[&[u8]]) -> Result<String, LayerInputError>
```

It accepts one through 64 nonempty caller-owned byte strings, preserves their
order, and writes each exact input's SHA-256 digest as an import. The three
existing prefix errors remain `MissingBasePrefix`, `EmptyPrefixFile { index }`,
and `TooManyImports { count, maximum }`. Do not narrow this API to exactly B3,
add a B3 allow-list, or describe successful hashing as authentication: the
producer binds only the bytes and order supplied by its caller. The ordinary
PIF reader remains responsible for checking the produced file against an
independently selected expected chain.

The producer uses only the normal PIF writer and SHA-256 dependencies. Kernel
loading, theorem checking and printer checks belong in development tests; do
not add a normal dependency on `pif-check`, `lean-kernel`, repository-relative
fixture paths or signing code. Keep the accepted error type and variants; do
not introduce or alias a proof-layer error family for this API.

## 4. Stage A — in-memory definition and proof checks

The first bounded implementation change adds or restores the producer and
tests it with the exact reviewed local B3 candidate bytes in memory. Under the
standalone route, after B3 is on main, repeat producer checks against that landed
B3 before publishing the producer source commit. Under VER33s, the reviewed producer source may instead be an
earlier owned-content commit in the selected suffix PR, consuming the exact
reviewed B3 bytes from main or an earlier commit. Check it at that commit and
again against the final PR tree. This stage emits no stable PIF fixture and no
CLI mode.
Acceptance requires all of the following:

1. The generated text has exactly the ordered three B3 imports and the five
   declarations above. Each declaration's full expected type is constructed
   independently, rather than inferred from the generated declaration.
2. The real reader loads the output after B3; every theorem is a theorem, every
   assumption footprint is empty, and the reviewed-file printer accepts the
   generated Int file against that loaded prefix. Check direct positive cases
   for `ofNat 1` equal to itself, `ofNat 0` unequal to `ofNat 1`, `negSucc 0`
   equal to itself and unequal to `negSucc 1`, and both mixed-constructor
   orders returning false.
   If independent expected-type aliases are materialized in a separate
   ProofSide PIF file, that ephemeral file imports all four B4 files, including
   the generated Int file; it is excluded from the base and no shorter import
   list is reused.
3. Independently forged mixed-constructor equations with a true result are
   rejected by the kernel with the expected type mismatch. Prefix validation
   covers zero entries, an empty entry and an over-limit entry without changing
   the three error variants.
4. Supplying B3 bytes in a different order may produce a file bound to those
   caller bytes; loading that file against the actual B3 chain must fail at the
   Int file import boundary. This is a reader refusal, not producer membership
   validation.

This stage proves that the candidate generator emits a well-typed file for the
tested base. It does not make that output a repository fixture or admitted L1
member.

## 5. Stage B — stable fixture, CLI, and repository-input route

Only after Stage A is reviewed and B3 is available, a second bounded change
adds the generated `adl-int.pif` fixture, CLI support, and its external-input
routing together. For standalone publication, B3 is on main; Stage A need not
land in a separate PR. Under VER33s, B3 or earlier prefix content may be an
earlier owned-content commit in the selected suffix PR. Test the exact earlier
prefix at its owning content commit and rerun all applicable checks at the final
PR head.
The CLI accepts exactly:

```text
adl-prelude --int <prelude.pif> <adl-core.pif> <adl-nat.pif>
```

It reads three regular files in that order using the existing per-file 64 MiB
bounded reader and emits bytes identical to `generate_int` over the same
inputs. Reject wrong argument counts before opening any path. In particular,
bare `--int` with no paths must be a usage error even if a regular file named
`--int` exists in the current directory; it must not fall through to the
legacy one-path mode. Preserve existing `--nat` behavior and legacy one-path support for unknown bare filenames and explicit paths such
as `./--int`. Test unknown or not-yet-shipped bare mode names as legacy inputs
at this stage; when a later stage ships a name, replace that expectation with
its mode and arity tests.
Tests cover the reserved token, `./--int` file input, an unknown-name positive
case, and invalid `--int` path counts of zero, one, two and four, using missing
paths to prove rejection happens before file access.

The new fixture path is an exact external input for the Rust
`adl-prelude` consumer in the Go repository-input registry. Add the positive
route, fallback/hash-input coverage, and negative lookalike/language-filter
tests in the same publication change. Tests must identify the literal fixture
path independently of the production route table so deleting the registry row
cannot erase its own positive assertion. The future committed fixture must be
byte-identical to newly generated CLI output and retain the complete B3
imports. Both outputs must also equal the bytes from the accepted reviewed
local candidate at `ae6539565abedd6c78222378973813096e7932f6`, whose independent
SHA-256 known-answer value is
`683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac`.
This is a regeneration regression test, not a governed pin or admission rule.

## 6. Boundary

These are unsigned candidate bytes. This contract creates no role pin,
allow-list entry, rules pin, sign-off, trusted identity or release admission.
Adding this file consumes one VER32 3.7 chain slot; a sign-off for B3 does not
cover the four-file prefix. Any later consumer on a longer prefix regenerates
imports and rechecks its model, goals and evidence against that exact base.
`Adl.Int.beq_spec` remains ADL-004a.4b work. The definition and its constructor
equations do not complete ADL-004a, G-M1, G4, source equivalence or any
publication gate.

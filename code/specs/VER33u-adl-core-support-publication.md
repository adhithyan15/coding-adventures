# VER33u — ADL-004a.7g B8 core-support publication plan

**Status:** Operational publication contract for the adopted finite inventory. It refines
[VER33i](VER33i-adl-004a-7g-core-support-manifest.md); it adds no adoption authority or new
approval prerequisite. This document does not claim that B8 is on `main`, admitted, signed, or
validated on a published prefix.

## 1. Purpose and state boundary

VER33 §5.2 and the authoritative backlog separately adopted the exact six-member inventory.
VER33i's three independent prerequisites remain: (1) approval of all six private member leaves
and their required tests, (2) approval of the manifest, and (3) approval of the separate dual
primary/backlog inventory adoption. Member preparation may proceed after its own reviewed
member contract, over the reviewed B7 bytes. These three approvals gate the combined Stage B
public generator/API and subsequent CLI/artifact work; they do not gate preparation of the same
six leaves. This operational plan neither repeats nor waives those approvals. Stable combined
source publication requires the exact B7 parents on `main` and fresh checks against those
parents. Do not invent an additional `main`-landing gate for each internal build/check stage.

The publication target is one `adl-core-support.pif` appended after B7, with the exact 21
records and ABI already fixed by VER33 §5.2 and VER33i. It has six definitions and fifteen
theorems in group sizes `3/3/3/5/5/2`. The B8 profile is `adl-core-support 0.1`; it is not a
role pin, allow-list entry, signed authorization, or a general one-file-per-helper policy.
Preserve the original six ABI, binder-visibility, universe, argument-order, and equation
contracts. Do not extend the inventory or change the B7 files.

## 2. Immutable prefix and candidate identity

The seven physical B7 files, in order, and their SHA-256 digests are:

| File | SHA-256 |
|---|---|
| `prelude.pif` | `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2` |
| `adl-core.pif` | `e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd` |
| `adl-nat.pif` | `f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520` |
| `adl-int.pif` | `683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac` |
| `adl-int-additive.pif` | `2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee` |
| `adl-int-multiplicative.pif` | `0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0` |
| `adl-order.pif` | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |

These digests identify the reviewed candidate prefix; the publication branch must first verify
the same bytes and digest order on current `main`. The reviewed private candidate for
`adl-core-support.pif` is 595 lines and 12,385 bytes, SHA-256
`47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436`. This is provenance for
the local candidate, not evidence that this file exists on `main` or is accepted there. Any
different bytes, imports, predecessor digest, or profile requires renewed review of the exact
candidate.

## 3. Staged implementation and review record

Keep each stage attributable in commits and test records. These are review/content boundaries,
not separate `main`-landing prerequisites. Each private helper preparation is authorized by its
own reviewed member contract and uses the reviewed B7 bytes. The three VER33i approvals gate
combined Stage B and later public API/artifact work, not those member preparations.

### A. Six private member preparations

Prepare the six helpers in adopted order: `Option.isSome`, `Bool.beq`, `foldRange`,
`Option.beqBy`, `Result.beqBy`, and `Prod.beqBy`. Reuse the reviewed member bodies from
`core_support_builders` and its six member modules; do not duplicate helper definitions or alter
the single-member ABIs. The shared emitter/module factoring is reviewed at source
`7d335f824cee81b7bd0ca6c63491e9316e1474ea`.
The reviewed private producer sources are `13de5364af1f7b5470cc9804b8cb1f4081a90958`,
`59d5346e0765246101c93ebef1f1fe009ebd9d17`, `4a626419dc5a16db161af0f4f2cb29d990e014b4`,
`f00fa83e58f6737ea221a894778c417a049de917`, `6ed5849e1b07dec5153e8cb895d6009c984b4f67`,
and `546acea71f1eb899bcb94eded52c8a8d746ea372`, respectively; the Prod lesson is
`8599fc5c831a5ae46ad1a00e25e4bf9378ae5d97`. Treat those as source provenance, not as
additional prerequisites or a mandate to merge their branches.
The pre-factoring B7 output hashes, in the same order, are `3c9d52a3f7afd847cd421226857fc1bf913ab850a51c429cc2771e52b5f87d26`,
`e4f63be53ed30633e6df4af274262147796137fb4f6f6bdc2eac511c84a536db`,
`ed3138413dbc385be703677f72dab467583fc453069780a4a1ccabde7e7234f7`,
`fc620f37ab0bb563e35404f5f534ee4d317d3b1a419a149e361b1b298c395c7c`,
`6b26dbcce3c408c955afbb4ce781f6e119048cb80c95c8676c7508cd5cebfc01`, and
`57c9625e1435908c67d6aadb8a11c88a9ff100aeb609f1292ca70ab2087d0800`. Compare these outputs
and the complete raw declaration records before and after sharing the emitters.
Keep the preparation surface test-only until the combined public API is implemented. Record each
private B7 output digest and raw declaration identity before and after factoring so unchanged
member outputs are demonstrated. Retain each member's independent full-type and raw-binder
checks, grounds, forged-equation refusal, empty footprint, and reviewed-file checks. A member's
preparation commit is not complete acceptance of the six-member implementation until all six
are present and their required checks pass. Bounded commits may split bodies, types, wire checks,
ground cases, or mutants; do not require six large feature PRs.

### B. One public prefix generator

Add only `generate_core_support(prefix: &[&[u8]]) -> Result<String, LayerInputError>` as the
public generator. Reuse the ordinary writer and SHA-256 path. Validate prefix shape before any
writer or hashing work using the existing shape-first order/add/mul prefix pattern. The exact
public errors, in precedence order, are: zero files gives `MissingBasePrefix`; more than 64
gives `TooManyImports { count, maximum: 64 }`; otherwise the first empty file gives
`EmptyPrefixFile { index }`; otherwise a count other than seven gives
`WrongCoreSupportPrefixLength { count, expected: 7 }`. Preserve all existing APIs. Existing
count-first behavior remains unchanged only in the original private preparation wrappers.

Exercise nonempty six- and eight-file inputs, empty inputs at lengths six and eight, over-limit
input even when an entry is empty, every empty position in a seven-file list, and seven opaque
nonempty buffers. The opaque case establishes only that output imports bind the supplied bytes;
it does not establish B7 membership or authorize a base. A reordered real B7 list must produce a
candidate whose ordered-import check fails with the exact reader import-mismatch diagnostic.
No partial helper file is returned for any refusal.

### C. Complete candidate acceptance

Run the acceptance below against one complete B8 candidate generated in memory after the exact
B7 prefix. Do not read or include the committed B8 fixture during Stage C. Once Stage D creates
the fixture, API/CLI/fixture equality must be established and every Stage C check replayed on
the committed bytes before publication.

1. **Inventory, aliases, and types.** Check the exact 21 names, declaration order, and kinds
   from VER33 §5.2 / VER33i; require no goals and empty transitive axiom footprints for all 21.
   Independently construct a separate eight-import `ProofSide` file with six definition aliases
   and fifteen theorem aliases, each bound at its literal full polymorphic Pi type. Use the
   actual constant universe instantiations `[u]` for `isSome`, `foldRange`, and `Option.beqBy`,
   `[u, v]` for `Result.beqBy` and `Prod.beqBy`, and `[]` for `Bool.beq`. Check exact structured
   alias names `Checks.CoreSupport.00` through `.20`, kinds, and declaration records: definition
   aliases at indices `00`, `03`, `06`, `09`, `14`, and `19`, and theorem aliases at all other
   indices. Capture the 21 actual binding CTE type byte strings before reading any aliases;
   compare them with the independently built literal alias types before normalization. Also
   require raw full `DeclModel` equality for the six member declaration groups against the six
   pinned private preparations. Inspect raw wire
   binder metadata, explicit type arguments, and argument order for each telescope, callback,
   constructor, recursor motive, and minor premise. Check the five native constructor visibility
   records from the `bde2cb17e21ddce56256970b0f154db62981f4e1` reviewed B8 acceptance:
   `Option.none`, `Option.some`,
   `Pif.Result.ok`, `Pif.Result.err`, and `Prod.mk`, in their B7 records. Kernel interning is not
   a substitute for raw wire metadata.
2. **Portable ground corpus.** Run six fresh `ProofSide` files, each importing exactly B7+B8,
   and retain all 44 theorem records, grouped by member as `3/8/3/8/18/4`. Appendix A gives the
   portable case inventory with concrete inputs, callback definitions, carrier/universe
   assignments, and expected outputs. Preserve the fold accumulator/index-order discriminator,
   asymmetric and non-reflexive callbacks, constructor orders, and opposite-universe cases.
3. **Six well-formed forged equations.** Mutate only the complete candidate's target theorem
   RHS: `Adl.Option.isSome_none` to `Bool.true`; `Adl.Bool.beq_true_left` to `Bool.false`;
   `Adl.foldRange_succ` to the previous same-typed folded accumulator;
   `Adl.Option.beqBy_none_none` to `Bool.false`; `Adl.Result.beqBy_ok_err` to `Bool.true`; and
   `Adl.Prod.beqBy_mk_mk` to `Bool.true`. With unmutated B7+B8, separately type-check each
   changed theorem proposition as `Prop` in a separate test-local `ProofSide` witness importing
   exactly unmutated B7+B8. In each whole-file mutant, keep imports, original body, every other
   declaration, and the original target proof unchanged.
   Read each complete mutant from fresh canonical B7 and require exactly
   `PifError::Kernel(KernelError::TypeMismatch { .. })`, not parse, import, or ill-formed-
   proposition failure.
4. **Generated bytes and reader/printer.** Require deterministic API regeneration with the
   reviewed candidate KAT: 595 lines, 12,385 bytes, SHA-256
   `47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436`. Run the ordinary
   reviewed-file check and reader/printer roundtrip on generated in-memory bytes. Verify all
   seven B7 hashes remain unchanged. Use ordinary PIF reader and printer limits; this plan
   claims no larger resource bound.

Retain member-level forged controls as well as the six complete-candidate mutants. Definitions
and constructor equations do not imply comparator reflection or algebraic laws.

### D. Atomic fixture, CLI, and Go route

Add the complete fixture and its consumer route together, after the API and in-memory B8
acceptance pass. First require byte equality between API output, CLI output, and the committed
fixture, then replay every Stage C check with those committed fixture bytes as the B8 input.
The CLI mode is `--core-support` with exactly seven paths in B7 order. Each
input is a regular file read with the existing 64 MiB per-file limit, including the read-time
`limit + 1` check. Verify an exactly-64-MiB valid input is accepted and a 64-MiB-plus-one input
is refused. Do not add aggregate input or generated-output limits. API, CLI, and fixture must
produce identical bytes.

Run the real binary in private child working directories. For every wrong count from zero
through six and for eight operands, require usage status 2 and empty stdout before file access;
where useful, pass nonexistent sentinel paths to prove the inputs are not opened. Also test with
a valid PIF file named `--core-support` in that directory. Preserve the
explicit `./--core-support` file escape and unknown future bare filenames. Once this mode exists,
update the relevant future-mode positive control so it tests an unreserved filename rather than
treating `--core-support` as a generic path. Exercise input-size boundaries without implying a
total-chain or output cap.

Add the exact fixture path `code/specs/data/pif/adl-core-support.pif` as an input to
`rust/adl-prelude`. Go tests must prove the exact eight-file route and metadata path list,
language filtering, required consumer missing-package behavior, fallback/hash inputs, Kiln
behavior, and lookalike non-matches. Keep the route literal; do not use a broad prefix or glob.

## 4. Final artifact-publication tree and retained limits

Stages A–C may be split into reviewable source commits and PRs; this plan does not require a
single mega-PR for all internal checks. The artifact-publication tree must contain the complete
candidate, the atomic fixture/CLI/Go route, and the relevant acceptance tests; it may build on
already-reviewed source-stage commits. Before landing that artifact tree, rerun the owning
acceptance suites, including all Stage C checks on the committed candidate bytes, against the
landed B7 digests. Review the exact source delta and fixture bytes, obtain independent technical
and security review of the exact final head, and pass protected CI on that same head. A changed
head requires affected checks and reviews again. After merge, verify the merged tree, fixture
SHA/length, and exact B7 byte mapping; do not infer publication from an earlier candidate or
merge-queue state.

This plan does not add reflection helpers, laws, pins, Claims, keys, signatures, admission,
G4, source equivalence, or completion of ADL-004a/ADL-003a. It does not change VER32 wire
semantics, role policy, or signed bases. Any later signed model must bind the full ordered prefix
and its own authorized goals under VER32.

## Appendix A. Portable ground-vector inventory

These cases are the portable semantics inventory for the six independent full-B8 proof files.
`false` and `true` name the Bool constructors. `C(x,y) = x ∧ ¬y`, `E(x,y) = y ∧ ¬x`,
`C2(x,y) = ¬x ∧ y`, `Cleft(x,y) = x`, `Czero(x,y) = false`, and
`Ctrue(x,y) = true`. `Eopt(left,right) = isSome(left)`, ignoring `right`. For the plain
Bool/Bool Result rows, `C` is the success comparator and `E` is the error comparator; for the
plain Bool/Bool Prod rows, `C` is the first-component comparator and `C2` the second. Explicit
alternate callbacks in other rows take precedence. All callback definitions are total
functions; none is assumed to reflect equality. `Type0` means `Sort 1`. Each row is a theorem
asserting the listed result for the named helper application.

| Group / theorem | Carrier, inputs, and callback | Expected |
|---|---|---|
| isSome / `Checks.Option.none_false` | `α=Bool, u=0`; `isSome (none : Option.{0} Bool)` | false |
| isSome / `Checks.Option.some_false_true` | `α=Bool, u=0`; `isSome (some false : Option.{0} Bool)` | true |
| isSome / `Checks.Option.high_type_some_bool` | `α=Type0, u=1`; `isSome (some Bool : Option.{1} Type0)` | true |
| Bool.beq / `Checks.Bool.eq_ff` | Bool, no universes; `beq false false` | true |
| Bool.beq / `Checks.Bool.neq_ff` | Bool, no universes; `not (beq false false)` | false |
| Bool.beq / `Checks.Bool.eq_ft` | Bool, no universes; `beq false true` | false |
| Bool.beq / `Checks.Bool.neq_ft` | Bool, no universes; `not (beq false true)` | true |
| Bool.beq / `Checks.Bool.eq_tf` | Bool, no universes; `beq true false` | false |
| Bool.beq / `Checks.Bool.neq_tf` | Bool, no universes; `not (beq true false)` | true |
| Bool.beq / `Checks.Bool.eq_tt` | Bool, no universes; `beq true true` | true |
| Bool.beq / `Checks.Bool.neq_tt` | Bool, no universes; `not (beq true true)` | false |
| foldRange / `Checks.foldRange_ground_0` | `A=Nat, u=0`; `foldRange 0 5 step`, `step(a,i)=2*a+(i+1)` | 5 |
| foldRange / `Checks.foldRange_ground_1` | `A=Nat, u=0`; `foldRange 1 5 step`, `step(a,i)=2*a+(i+1)` | 11 |
| foldRange / `Checks.foldRange_ground_2` | `A=Nat, u=0`; `foldRange 2 5 step`, `step(a,i)=2*a+(i+1)` | 24 |
| Option.beqBy / `Checks.Option.beqBy_ground.none_none` | `A=Bool, u=0`; `beqBy C none none` | true |
| Option.beqBy / `Checks.Option.beqBy_ground.none_some_false` | `A=Bool, u=0`; `beqBy C none (some false)` | false |
| Option.beqBy / `Checks.Option.beqBy_ground.some_true_none` | `A=Bool, u=0`; `beqBy C (some true) none` | false |
| Option.beqBy / `Checks.Option.beqBy_ground.some_true_some_false` | `A=Bool, u=0`; `beqBy C (some true) (some false)` | true |
| Option.beqBy / `Checks.Option.beqBy_ground.some_false_some_true` | `A=Bool, u=0`; `beqBy C (some false) (some true)` | false |
| Option.beqBy / `Checks.Option.beqBy_ground.some_true_some_true` | `A=Bool, u=0`; `beqBy C (some true) (some true)` | false |
| Option.beqBy / `Checks.Option.beqBy_ground.nat_beq_zero_zero` | `A=Nat, u=0`; callback `Adl.Nat.beq`; `some 0`, `some 0` | true |
| Option.beqBy / `Checks.Option.beqBy_ground.type_zero_payload_bool_false_comparator` | `A=Type0, u=1`; callback `Czero`; `some Bool`, `some Bool` | false |
| Result.beqBy / `Checks.Result.ok_bool_0` | `A=Bool,E=Bool,u=0,v=0`; `ok false`, `ok false`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.ok_bool_1` | `A=Bool,E=Bool,u=0,v=0`; `ok false`, `ok true`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.ok_bool_2` | `A=Bool,E=Bool,u=0,v=0`; `ok true`, `ok false`; callbacks `C,E` | true |
| Result.beqBy / `Checks.Result.ok_bool_3` | `A=Bool,E=Bool,u=0,v=0`; `ok true`, `ok true`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.err_bool_0` | `A=Bool,E=Bool,u=0,v=0`; `err false`, `err false`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.err_bool_1` | `A=Bool,E=Bool,u=0,v=0`; `err false`, `err true`; callbacks `C,E` | true |
| Result.beqBy / `Checks.Result.err_bool_2` | `A=Bool,E=Bool,u=0,v=0`; `err true`, `err false`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.err_bool_3` | `A=Bool,E=Bool,u=0,v=0`; `err true`, `err true`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.mixed_ok_err` | `A=Bool,E=Bool,u=0,v=0`; `ok false`, `err false`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.mixed_err_ok` | `A=Bool,E=Bool,u=0,v=0`; `err true`, `ok true`; callbacks `C,E` | false |
| Result.beqBy / `Checks.Result.option_ok_true_false` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `ok true`, `ok false`; callbacks `Cleft,Eopt` | true |
| Result.beqBy / `Checks.Result.option_ok_false_true` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `ok false`, `ok true`; callbacks `Cleft,Eopt` | false |
| Result.beqBy / `Checks.Result.option_none_some` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `err none`, `err (some Bool)`; callbacks `Cleft,Eopt` | false |
| Result.beqBy / `Checks.Result.option_some_none` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `err (some Bool)`, `err none`; callbacks `Cleft,Eopt` | true |
| Result.beqBy / `Checks.Result.option_mixed_ok_err` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `ok true`, `err none`; callbacks `Cleft,Eopt` | false |
| Result.beqBy / `Checks.Result.option_mixed_err_ok` | `A=Bool,E=Option.{1} Type0,u=0,v=1`; `err none`, `ok true`; callbacks `Cleft,Eopt` | false |
| Result.beqBy / `Checks.Result.type0_ok_bool` | `A=Type0,E=Bool,u=1,v=0`; `ok Bool`, `ok Bool`; callbacks `Czero,C` | false |
| Result.beqBy / `Checks.Result.bool_err_true_false` | `A=Type0,E=Bool,u=1,v=0`; `err true`, `err false`; callbacks `Czero,C` | true |
| Prod.beqBy / `Checks.Prod.true_true` | `A=Bool,B=Bool,u=0,v=0`; `(true,false)`, `(false,true)`; callbacks `C,C2` | true |
| Prod.beqBy / `Checks.Prod.only_ca_false` | `A=Bool,B=Bool,u=0,v=0`; `(false,false)`, `(true,true)`; callbacks `C,C2` | false |
| Prod.beqBy / `Checks.Prod.only_cb_false` | `A=Bool,B=Bool,u=0,v=0`; `(true,false)`, `(false,false)`; callbacks `C,C2` | false |
| Prod.beqBy / `Checks.Prod.distinct_universes` | `A=Type0,B=Bool,u=1,v=0`; `(Bool,true)`, `(Bool,false)`; callbacks `Ctrue,C` | true |

This appendix records the 44 actual ground records; it is not a proof that the definitions
reflect equality. The accepted source inventory is `4a7d8a5884cea2ac51fbb78d7fb3662c43f420d4`
and the complete-candidate mutation inventory is
`719a5726360a3caa6bef379cf4b872aa60ea6cc6`; combined local acceptance remains subject to exact
candidate review.

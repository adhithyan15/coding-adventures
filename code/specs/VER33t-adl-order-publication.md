# ADL-004a.6: complete Nat and Int order companion

**Status:** publication contract only. This document specifies local preparation and the later
complete B7 artifact. It does not publish code, an API, a fixture, CLI mode, Go input route,
allow-list entry, pin, or signature. The existing B3–B6 bases remain exact and unchanged.

This contract refines the finite comparison mappings in [VER33](VER33-warrant-algorithm-definition-language.md)
§5.4. Complete prefix imports follow [VER32](VER32-proof-interchange-format.md) §3.7 and the
append-only rule in VER33 §5.2. Immediate equations here are definition checks; they do not prove
order laws, reflection, G4, or completion of ADL-004a.

## 1. One complete Nat and Int layer

Define the notation `S n = Nat.succ n`, `P n = Int.ofNat n`, and
`N n = Int.negSucc n`. The candidate layer contains exactly these four helpers:

| Name | Type | Definition |
|---|---|---|
| `Adl.Nat.ble` | `Nat → Nat → Bool` | `ble 0 n = true`; `ble (S m) 0 = false`; `ble (S m) (S n) = ble m n` |
| `Adl.Nat.blt` | `Nat → Nat → Bool` | `blt m n = ble (S m) n` |
| `Adl.Int.le` | `Int → Int → Bool` | Four signed cases below, using `Adl.Nat.ble` |
| `Adl.Int.lt` | `Int → Int → Bool` | The same four signed cases, using `Adl.Nat.blt` |

The signed cases are:

| Operands | `Adl.Int.le` | `Adl.Int.lt` |
|---|---|---|
| `P m`, `P n` | `Adl.Nat.ble m n` | `Adl.Nat.blt m n` |
| `P m`, `N n` | `false` | `false` |
| `N m`, `P n` | `true` | `true` |
| `N m`, `N n` | `Adl.Nat.ble n m` | `Adl.Nat.blt n m` |

`N n` represents `-(n + 1)`, so the negative/negative comparison reverses the magnitude
arguments as `n, m`; it does not add a successor to either argument. `Adl.Nat.blt` is the strict
helper, and `Adl.Nat.ble` is non-strict. These definitions add no transitivity, antisymmetry,
reflexivity, totality, order/addition compatibility, or equality-reflection theorem.

There is one physical companion, `code/specs/data/pif/adl-order.pif`, after the exact B6 prefix:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`
6. `adl-int-multiplicative.pif`

Their expected SHA-256 digests are, in that order:

```text
f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2
e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd
f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520
683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac
2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee
0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0
```

Preserve all six B6 byte files byte-for-byte. The appended B7 file imports exactly those six
raw digests in order and
contains no goals. Do not insert an order file before B6, split Nat and Int into separate stable
files, or emit a Nat-only intermediate artifact. A longer signed base requires a new exact
prefix, model/proof regeneration, goals, aggregate, and authorization; this document supplies
none of them.

The complete declaration inventory and physical order are:

| # | Full structured name | Kind |
|---:|---|---|
| 1 | `Adl.Nat.ble` | definition |
| 2 | `Adl.Nat.ble_zero` | theorem |
| 3 | `Adl.Nat.ble_succ_zero` | theorem |
| 4 | `Adl.Nat.ble_succ_succ` | theorem |
| 5 | `Adl.Nat.blt` | definition |
| 6 | `Adl.Nat.blt_eq_ble_succ` | theorem |
| 7 | `Adl.Nat.blt_zero` | theorem |
| 8 | `Adl.Nat.blt_succ` | theorem |
| 9 | `Adl.Int.le` | definition |
| 10 | `Adl.Int.le_ofNat_ofNat` | theorem |
| 11 | `Adl.Int.le_ofNat_negSucc` | theorem |
| 12 | `Adl.Int.le_negSucc_ofNat` | theorem |
| 13 | `Adl.Int.le_negSucc_negSucc` | theorem |
| 14 | `Adl.Int.lt` | definition |
| 15 | `Adl.Int.lt_ofNat_ofNat` | theorem |
| 16 | `Adl.Int.lt_ofNat_negSucc` | theorem |
| 17 | `Adl.Int.lt_negSucc_ofNat` | theorem |
| 18 | `Adl.Int.lt_negSucc_negSucc` | theorem |

Compare full structured names, not only final components. Namespace components distinguish
declarations even when they share a component. The declaration kind and order are part of the
fixture contract.

## 2. Stage A1: private Nat-order preparation

After this contract is reviewed, a test-only preparation may build the Nat subset in memory over
the six exact B6 inputs. Its PIF profile is `adl-order-preparation 0.1`. It contains the first
eight declarations in §1: `Adl.Nat.ble`, its three theorems, `Adl.Nat.blt`, and its three theorems.
Use the same Nat builders and Nat test helpers when the complete generator is added in A2. This
test-only source may be landed after its own review and checks once the exact B6 source parents
are on `main`; A2 need not be complete to land the private preparation. Any limited B3–B6 test
authorization does not make a B7 artifact publishable.

This preparation is compiled only for tests. It creates no public generator, stable Nat-only
file, CLI mode, repository-input route, pin, signature, or release evidence. The independent
expected-type file imports the six B6 byte files and the actual ephemeral preparation, bound by
their ordered raw digests. Construct the expected signatures and equation types separately from
the producer builders.

The eight expected probe records are exact, full-name theorem declarations:

| Probe name | Expected statement |
|---|---|
| `Checks.NatOrder.ble_signature` | `@Eq.{1} (Nat → Nat → Bool) Adl.Nat.ble Adl.Nat.ble` |
| `Checks.NatOrder.blt_signature` | `@Eq.{1} (Nat → Nat → Bool) Adl.Nat.blt Adl.Nat.blt` |
| `Checks.NatOrder.ble_zero` | `∀ n, Eq Bool (ble 0 n) true` |
| `Checks.NatOrder.ble_succ_zero` | `∀ m, Eq Bool (ble (S m) 0) false` |
| `Checks.NatOrder.ble_succ_succ` | `∀ m n, Eq Bool (ble (S m) (S n)) (ble m n)` |
| `Checks.NatOrder.blt_eq_ble_succ` | `∀ m n, Eq Bool (blt m n) (ble (S m) n)` |
| `Checks.NatOrder.blt_zero` | `∀ m, Eq Bool (blt m 0) false` |
| `Checks.NatOrder.blt_succ` | `∀ m n, Eq Bool (blt m (S n)) (ble m n)` |

For each signature check, build the carrier `T = Nat → Nat → Bool` independently and use
`@Eq.refl.{1} T f` for the corresponding actual definition constant `f`; do not infer the
expected function type from the producer's declaration. For each equation check, use the
corresponding actual theorem constant as proof of the independently constructed statement. Require
exactly these eight accepted probe records, each a theorem. Require the ephemeral file to have the
eight declarations and kinds in §1 order, no goals, empty transitive axiom footprints for all
eight declarations, and a `check_reviewed_file` printer/reader round trip.

Run all eleven original Nat grounds in one independent ground check file that imports B6 plus the
preparation. Use `0`, `1 = S 0`, and `2 = S 1`:

| Function | Inputs | Expected result |
|---|---|---|
| `ble` | `(0,0)`, `(0,2)`, `(1,1)`, `(1,2)` | `true` |
| `ble` | `(1,0)`, `(2,1)` | `false` |
| `blt` | `(0,1)`, `(1,2)` | `true` |
| `blt` | `(0,0)`, `(1,0)`, `(2,1)` | `false` |

Also build a separate well-typed false proposition `∀ m : Nat, Eq Bool (blt m m) true` with
lambda evidence `λ m : Nat, Eq.refl Bool true` unchanged. Reading this fresh ProofSide file against
B6 plus the preparation must return exactly
`PifError::Kernel(KernelError::TypeMismatch { .. })`. A parse, shape, import, or other kernel
error is not a passing negative control. A1 may be prepared locally against reviewed B6 bytes,
but it is not the complete helper layer or a released prefix. Preserve the private preparation's
own input controls: zero, five, and seven buffers return `PrefixError::WrongLength` with the
observed count and expected count six; swapping B6 inputs 3 and 4 may generate a file, but reading
it against canonical B6 with canonical expected imports returns exactly `PifError::ImportMismatch`.
Landing the private test source requires fresh A1 review/checks and the exact B6 sources on `main`;
the B7 artifact, CLI, and repository route require completed A2 acceptance as well.

## 3. Stage A2: complete in-memory producer

After A1 review, implement the complete file by enabling the same Nat builders and adding
`Adl.Int.le`/`Adl.Int.lt` and their equations. A2 source may be landed only after its own review,
full checks, and the exact B6 source parents are on `main`. Add only this public API:

```rust
pub fn generate_order(prefix: &[&[u8]]) -> Result<String, LayerInputError>
```

It accepts exactly the six B6 byte buffers in §1 and emits the complete B7 text in memory. Reuse
the existing writer and SHA-256 path. Add no public helper, production parser/kernel/checker
dependency, extra declaration, partial-output mode, or semantic interpretation of arbitrary
prefix bytes. Preserve all existing public APIs, normal dependencies, and B6 bytes; keep every
existing profile unchanged and use the specified `adl-order 0.1` profile for this candidate.
Imports bind the supplied bytes; only the ordinary reader decides whether a generated file
belongs after canonical B6.

Validate every shape before creating a writer or hashing any input, in this order:

1. zero buffers: `MissingBasePrefix`;
2. more than the 64-import limit: `TooManyImports { count, maximum: 64 }`;
3. otherwise, first empty buffer: `EmptyPrefixFile { index }`;
4. otherwise, a count other than six: `WrongOrderPrefixLength { count, expected: 6 }`;
5. only six nonempty buffers are hashed and emitted.

Tests pin five and seven nonempty buffers as wrong length; five and seven buffers with an empty
member as `EmptyPrefixFile` at that index; 65 buffers with an empty member as `TooManyImports`;
and six opaque nonempty buffers as a successful deterministic output with their ordered digests.
Opaque buffers demonstrate only hashing behavior, not B6 membership or authorization. With the
real six inputs reordered, the producer may emit the imports in that supplied order; a reader
given the canonical B6 environment and expected imports must refuse the result with
`ImportMismatch`.

## 4. Stage A2 independent acceptance

Load the public candidate after actual B6 using the ordinary PIF reader. Assert the exact 18
full-name inventory and order in §1, all four definitions and fourteen theorems have their
required kinds, no goals are present, all eighteen transitive axiom footprints are empty, and
`check_reviewed_file` accepts the generated file and printer round trip.

Build one independent ProofSide check file over the six B6 byte files and the actual B7 candidate,
with all imports bound by their ordered raw digests. Its 18 full-name records are four function
signatures and fourteen equation types,
each declared as a theorem. For each function signature use a separately built literal
`T → T → Bool` carrier and `@Eq.{1} (T → T → Bool) f f` with `@Eq.refl.{1} (T → T → Bool) f`
for the actual definition `f`; specifically `T=Nat` for `ble`/`blt` and `T=Int` for `le`/`lt`.
This forces the kernel to check the actual constant against the independent signature. For only
the fourteen equation probes, build the full universal `Eq Bool` proposition independently and
use its corresponding actual B7 theorem as proof. Do not reuse the producer term builder,
derive expected types from inferred declarations, or compare only final name components.

The independent probe names are:

```text
Checks.Order.ble_signature
Checks.Order.ble_zero
Checks.Order.ble_succ_zero
Checks.Order.ble_succ_succ
Checks.Order.blt_signature
Checks.Order.blt_eq_ble_succ
Checks.Order.blt_zero
Checks.Order.blt_succ
Checks.Order.le_signature
Checks.Order.le_ofNat_ofNat
Checks.Order.le_ofNat_negSucc
Checks.Order.le_negSucc_ofNat
Checks.Order.le_negSucc_negSucc
Checks.Order.lt_signature
Checks.Order.lt_ofNat_ofNat
Checks.Order.lt_ofNat_negSucc
Checks.Order.lt_negSucc_ofNat
Checks.Order.lt_negSucc_negSucc
```

The four signatures use `Eq.refl` proofs; the fourteen equation records use their actual B7
theorem constants as proofs. The check file imports the six B6 byte files and the B7 candidate
in order, each bound by its raw digest. Require exactly these 18 accepted theorem records; check their full
structured names, theorem kinds, and absence of goals.

Repeat all eleven Nat ground cases from §2 against the public B7 file. Also check all sixteen
signed Int grounds below in the same independent ground suite. Here `P n = Int.ofNat n`,
`N n = Int.negSucc n`, `0 = Nat.zero`, `1 = S 0`, and `2 = S 1`:

| Function | Inputs | Expected result |
|---|---|---|
| `le` | `(P 0,P 0)`, `(P 1,P 1)`, `(P 1,P 2)`, `(N 0,P 1)`, `(N 2,N 2)`, `(N 2,N 1)` | `true` |
| `le` | `(P 2,P 1)`, `(P 1,N 0)`, `(N 1,N 2)` | `false` |
| `lt` | `(P 1,P 2)`, `(N 0,P 1)`, `(N 2,N 1)` | `true` |
| `lt` | `(P 2,P 1)`, `(P 1,N 0)`, `(N 2,N 2)`, `(N 1,N 2)` | `false` |

Keep three independent, well-typed false universal propositions in three fresh ProofSide files,
each with its own unchanged reflexivity evidence and full B7 imports:

1. `∀ m : Nat, Eq Bool (Adl.Nat.blt m m) true`, with lambda evidence `λ m : Nat, Eq.refl Bool true`;
2. `∀ m n : Nat, Eq Bool (Adl.Int.le (P m) (N n)) true`, with lambda evidence
   `λ m : Nat, λ n : Nat, Eq.refl Bool true`;
3. `∀ m : Nat, Eq Bool (Adl.Int.lt (N m) (N m)) true`, with lambda evidence
   `λ m : Nat, Eq.refl Bool true`.

For each file require exactly
`PifError::Kernel(KernelError::TypeMismatch { .. })`. Do not accept parse errors, malformed
files, import errors, or unrelated kernel failures as evidence that an incorrect proposition was
refused. These controls pin strictness, mixed-sign order, and negative equality independently.

The canonical generated bytes use profile `native` / `adl-order 0.1`, exactly six ordered B6
raw-digest imports, and the 18 declarations above. Pin the B7 output to this known answer before adding a
fixture:

| Output | Lines | Bytes | SHA-256 |
|---|---:|---:|---|
| `adl-order.pif` | 255 | 5,239 | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |

## 5. Ground-vector inventory

The ground suite is finite and exact: eleven Nat cases plus sixteen signed Int cases, for 27
total. Keep these vectors in the contract so the implementation cannot accidentally omit an
orientation or rely only on theorem checking:

| # | Check | Expected |
|---:|---|---|
| 1 | `ble 0 0` | `true` |
| 2 | `ble 0 2` | `true` |
| 3 | `ble 1 0` | `false` |
| 4 | `ble 1 1` | `true` |
| 5 | `ble 1 2` | `true` |
| 6 | `ble 2 1` | `false` |
| 7 | `blt 0 0` | `false` |
| 8 | `blt 0 1` | `true` |
| 9 | `blt 1 0` | `false` |
| 10 | `blt 1 2` | `true` |
| 11 | `blt 2 1` | `false` |
| 12 | `le (P 0) (P 0)` | `true` |
| 13 | `le (P 1) (P 1)` | `true` |
| 14 | `le (P 1) (P 2)` | `true` |
| 15 | `le (P 2) (P 1)` | `false` |
| 16 | `le (P 1) (N 0)` | `false` |
| 17 | `le (N 0) (P 1)` | `true` |
| 18 | `le (N 2) (N 2)` | `true` |
| 19 | `le (N 2) (N 1)` | `true` |
| 20 | `le (N 1) (N 2)` | `false` |
| 21 | `lt (P 1) (P 2)` | `true` |
| 22 | `lt (P 2) (P 1)` | `false` |
| 23 | `lt (P 1) (N 0)` | `false` |
| 24 | `lt (N 0) (P 1)` | `true` |
| 25 | `lt (N 2) (N 2)` | `false` |
| 26 | `lt (N 2) (N 1)` | `true` |
| 27 | `lt (N 1) (N 2)` | `false` |

The table is the acceptance inventory, not a general proof of order laws or an exhaustive
mathematical validation of all Nat/Int pairs.

## 6. Stage B: one fixture, CLI mode, and Go route

Only after A2 review may local Stage B preparation add one complete file at
`code/specs/data/pif/adl-order.pif`. Its bytes must equal both the public API and real CLI output,
with the six exact imports and KAT from §4. Preserve all six B6 input files byte-for-byte.

The public command is exactly:

```text
adl-prelude --order <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> <adl-int-additive.pif> <adl-int-multiplicative.pif>
```

It reads six regular files, each at most 64 MiB, in B6 order. Any wrong operand count (zero
through five, or more than six) returns usage with exit status 2 and empty stdout before opening
any operand. Test a valid PIF file literally named `--order` in a per-test private child working
directory and require bare `--order` to return usage rather than take the legacy path. Do not
change process-global CWD. `./--order` still names a legacy one-file input; unknown tokens and
unshipped future names, including `--core-support` until it ships, remain ordinary legacy file
inputs. Preserve every previously shipped mode.

Add `adl-order.pif` as the seventh exact literal path in the Go `rust/adl-prelude` external-input
consumer. Tests exercise the actual consumer selector with the canonical path, Rust language
filter, missing-required-consumer refusal while Rust is enabled, package fallback inputs, and
Kiln export. Negative paths include backup/suffix/prefix spellings, `pifx`, a docs-tree copy, and
backslashes. Update consumer metadata to seven PIF inputs. A path substring or absent-file check
does not replace selection of the real consumer.

Stage B is publishable only after the complete Stage A2 producer is reviewed and the exact B6
source parents required for publication are on `main`; rerun the API, fixture, CLI, reader, kernel,
printer, imports, and route checks against those exact sources. Local preparation may use reviewed
B6 candidates. Do not publish or admit an artifact on the strength of A1 alone.

## 7. Scope boundaries

This layer contains only the four definitions and fourteen immediate Eq Bool equations. It adds
no helper beyond the finite inventory, no Bool reflection, transitivity or other order law,
no ADL-008a conclusion, no claim, gate result, G4 evidence, allow-list entry, pin, signature,
certificate, or owner authorization. The local B6/B7 sequence does not amend signed B3–B6
prefixes and does not waive any prerequisite for ADL-004a→ADL-003a or a later signed model.

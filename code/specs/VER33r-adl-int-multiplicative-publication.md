# ADL-004a.5d: complete multiplicative layer publication contract

**Status:** implementation contract for the complete multiplicative layer. This document does not
publish an implementation, fixture, allow-list entry, pin, or signature. It follows the additive
layer and equations in [VER33](VER33-warrant-algorithm-definition-language.md) §5.2, §5.4, §5.5,
and §5.10, plus the complete-prefix import rules in
[VER32](VER32-proof-interchange-format.md) §3.7.

## 1. Scope, prefix, and declaration order

The layer defines `Adl.Nat.mul` as an internal helper and `Adl.Int.mul` as the signed multiplication
operation. There is no Nat-only physical file or partial multiplicative artifact. The exact B5
prefix is five caller-owned byte buffers, in this order:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`

Their reviewed fixture digests are respectively `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2`,
`e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd`,
`f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520`,
`683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac`, and
`2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee`. Preserve all five files
byte-for-byte.

Append exactly one physical file to this prefix, forming the six-file B6 chain. Its eight
candidate declarations, in physical order and with their required kinds, are:

1. definition `Adl.Nat.mul`
2. theorem `Adl.Nat.mul_zero`
3. theorem `Adl.Nat.mul_succ`
4. definition `Adl.Int.mul`
5. theorem `Adl.Int.mul_ofNat_ofNat`
6. theorem `Adl.Int.mul_ofNat_negSucc`
7. theorem `Adl.Int.mul_negSucc_ofNat`
8. theorem `Adl.Int.mul_negSucc_negSucc`

The new file imports exactly the five B5 digests in order and contains no goals. Names are compared
as full structured names: `Adl.Nat.mul` and `Adl.Int.mul` are different declarations despite their
shared last component `mul`. No proof-side file is part of B5 or B6.

## 2. Complete in-memory producer (Stage A)

After this contract is reviewed, local preparation may run against the exact reviewed B5 candidate
bytes, even before the additive file lands on main. Under the standalone route, publish Stage A only
after the complete additive prefix is on main and checks are repeated against its exact five files.
Under [VER33s](VER33s-adl-complete-prefix-delivery.md), Stage A may instead be an individually
reviewable source commit in the selected contiguous missing suffix after Core
is verified on main; run its candidate-owned checks at that commit and again at the final PR tree.
The PR is the landing boundary, not a substitute for a reviewable source commit.

The sole new public Rust producer signature is:

```rust
pub fn generate_int_multiplicative(
    prefix: &[&[u8]],
) -> Result<String, LayerInputError>
```

It returns the complete canonical B6 text in memory. Add no other public helper or dependency;
preserve the existing Int and additive APIs/ABIs, use the existing PIF writer and SHA-256 path, and
keep the kernel as a dev/test dependency only. Stage A does not write or commit a stable fixture,
add a CLI mode, register a fixture route, or create pins/signatures.

Validate every arity and buffer-shape condition before constructing the writer or hashing any
buffer. Preserve this public error precedence:

1. zero buffers: `MissingBasePrefix`;
2. more than the reader's 64-import cap: `TooManyImports`;
3. otherwise, the first empty buffer: `EmptyPrefixFile { index }`;
4. otherwise, a count other than five: `WrongMultiplicativePrefixLength { count, expected: 5 }`;
5. only a valid five-buffer shape is hashed and emitted.

Tests cover 65 buffers with an empty member (`TooManyImports`), four and six buffers each with an
empty member (`EmptyPrefixFile`), four and six nonempty buffers (`WrongMultiplicativePrefixLength`),
and a positive five-buffer opaque-byte case. The API hashes the caller's buffers and does not claim
to parse, recognize, or authenticate B5 membership. A separate reader control supplies the real
B5 files in the wrong order and requires `ImportMismatch` against the canonical preceding
environment.

## 3. Definitions and mandatory equations

The equations are those in [VER33 §5.4](VER33-warrant-algorithm-definition-language.md) and the
complete-layer requirement in §5.10. Use `M m n` for `Adl.Nat.mul m n`, `P n` for
`Int.ofNat n`, `N n` for `Int.negSucc n`, and `S n` for `Nat.succ n`:

```text
M m 0 = 0
M m (S n) = Pif.Nat.add (M m n) m
Adl.Int.mul (P m) (P n) = P (M m n)
Adl.Int.mul (P m) (N n) = Adl.Int.neg (P (M m (S n)))
Adl.Int.mul (N m) (P n) = Adl.Int.neg (P (M (S m) n))
Adl.Int.mul (N m) (N n) = P (M (S m) (S n))
```

Universally quantify every displayed Nat variable over `Nat`; the first two equations are at
result type `Nat`, and the four signed equations are at result type `Int`. The Nat recursion is on
its second operand and fixes the first operand in the step. Both
definitions use structural kernel recursors as specified by VER33 §5.5. The signed recursion
follows the four `Int.ofNat`/`Int.negSucc` cases; mixed signs use the already defined
`Adl.Int.neg`, while two negative operands produce a positive Nat product. Source-level `Nat * Nat`
continues to widen both operands to `Int` and returns `Int`; `Adl.Nat.mul` is only the internal
helper for `Adl.Int.mul`.

## 4. Independent kernel acceptance (Stage A)

Load the generated candidate with the real PIF reader. Assert its exact eight-declaration physical
inventory from §1, kinds, order, absence of goals, and an empty transitive axiom footprint for all
eight candidate declarations. Require printer/reader round-trip. The candidate-inventory check and
the expected-probe check are separate: the former checks two definitions and six equation
theorems; the latter checks eight distinct theorem probes.

Build all eight probe declarations independently of the producer's term builder, in a separate
writer over the complete B6 environment. For `Checks.Nat.mul_function_type`, set the expected type
literally to `@Eq.{1} T f f`, where `T = Nat → Nat → Nat` and `f = Adl.Nat.mul`; use
`@Eq.refl.{1} T f` as its proof. Do the same for `Checks.Int.mul_function_type`, with
`T = Int → Int → Int` and `f = Adl.Int.mul`. Applying equality at the separately constructed `T`
requires the actual constant to have that function type; do not construct a term for or compare
against the constant's inferred type. Build the other six expected universal equation types
independently, and use only the corresponding actual equation theorem constants as their proof
values. The probe file imports all six files in `[prelude, core, Nat, Int, additive,
multiplicative]` order. It never reuses the five-file prefix as its imports or derives expected
propositions with production helpers.

The eight probe theorem names are full, unique names: `Checks.Nat.mul_function_type`,
`Checks.Int.mul_function_type`, `Checks.Nat.mul_zero`, `Checks.Nat.mul_succ`,
`Checks.Int.mul_ofNat_ofNat`, `Checks.Int.mul_ofNat_negSucc`, `Checks.Int.mul_negSucc_ofNat`, and
`Checks.Int.mul_negSucc_negSucc`. Require exactly these eight accepted probe records, each a
theorem; do not identify probes by their final name component. Stage A also pins the generated
canonical text to the B6 byte KAT specified in §5, before any artifact is committed.

Ground checks cover `1 * 0 = 0`, `0 * (-3) = 0`, negative zero, `(-2) * (-3) = 6`, and both
mixed-sign directions. Include separately well-typed but false Nat and Int constructor-equation
propositions with their reflexivity evidence unchanged; the reader must return exactly
`PifError::Kernel(KernelError::TypeMismatch { .. })`. A parse error, malformed shape, import error,
or any other kernel failure does not satisfy either negative control.

## 5. Fixture and CLI publication (Stage B)

After Stage A is reviewed, local Stage B preparation may check the artifact and CLI against the
reviewed B5 bytes. For standalone publication, publish Stage B only after Stage A is on main and
checks are repeated against the exact B6 producer and B5 inputs. Under VER33s, Stage A and earlier
prefix files may be earlier owned-content commits in the selected contiguous suffix PR. Add the
fixture, CLI and route together in the Stage B content commit. Run each suite at the content commit
that introduces its checks and rerun all applicable checks at the final PR tree.

Commit one 175-line, 3,487-byte fixture at
`code/specs/data/pif/adl-int-multiplicative.pif`, SHA-256
`0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0`. Its bytes must equal the
Stage A API output and real CLI output exactly; the five preceding fixture files remain unchanged.
The CLI inputs are five regular files, each at most 64 MiB, in this exact form:

```text
adl-prelude --int-multiplicative <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> <adl-int-additive.pif>
```

A recognized mode token with wrong arity must exit with usage status 2 and empty stdout before
opening any operands. Test this with a valid PIF file named `--int-multiplicative` in a per-test
child working directory, without changing process-global CWD. The explicit relative path
`./--int-multiplicative` remains a legacy file input; unknown or not-yet-shipped bare names remain
legacy inputs, and future mode names are not reserved before introduction. These legacy-positive checks are stage-local:
when a later mode ships, its mode/arity tests replace the legacy expectation. Preserve prior modes.

Route the new fixture as the sixth literal ADL PIF input in the Go build-tool consumer. Verify the
real selector and filter behavior, plus the missing-required-consumer control: with Rust enabled,
a changed canonical fixture path, and `rust/adl-prelude` absent from discovered packages, selection
must error. Also test fallback and Kiln consumer behavior for the canonical path; exclude
backup-extension, `pifx`, docs-tree, backslash, prefix, and suffix lookalikes. Test the actual
consumer path and required-consumer behavior, not an absent-fixture condition or a substring/path
match alone.

## 6. Boundaries

This layer adds only the two definitions and six immediate equations. It adds no
commutativity/associativity theorem, other algebraic law, proof-side Claim, trust upgrade,
allow-list entry, signature, certificate, or G4 evidence. ADL-008a laws and any longer signed
prefix remain separate work. Hashes bind the exact supplied buffers as imports; they do not prove
those buffers are canonical B5 members or authenticate their source.

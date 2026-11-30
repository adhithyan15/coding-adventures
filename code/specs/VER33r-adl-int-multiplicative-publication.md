# ADL-004a.5d: complete multiplicative layer publication contract

**Status:** implementation contract for the complete multiplicative layer. This document does not
publish an implementation, fixture, allow-list entry, pin, or signature. It follows the additive layer and equations in [VER33](VER33-warrant-algorithm-definition-language.md)
§5.2, §5.4, §5.5, and §5.10, plus the complete-prefix import rules in
[VER32](VER32-proof-interchange-format.md) §3.7.

## 1. Scope and order

The layer defines `Adl.Nat.mul` and `Adl.Int.mul` in one complete physical file. The Nat definition
is an internal helper used by the signed definition. There is no Nat-only physical file or
partial multiplicative artifact.

The exact B5 prefix is five caller-owned byte buffers, in this order:

1. `prelude.pif`
2. `adl-core.pif`
3. `adl-nat.pif`
4. `adl-int.pif`
5. `adl-int-additive.pif`

Their reviewed fixture digests are respectively `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2`,
`e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd`,
`f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520`,
`683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac`, and
`2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee`. Preserve all five bytes.

The output is exactly one B6 file importing those five digests in order. No proof-side file is part
of B5 or B6. The new file contains exactly these eight declarations in this order: definitions
`Adl.Nat.mul`, `Adl.Int.mul`; theorems `Adl.Nat.mul_zero`, `Adl.Nat.mul_succ`,
`Adl.Int.mul_ofNat_ofNat`, `Adl.Int.mul_ofNat_negSucc`, `Adl.Int.mul_negSucc_ofNat`, and
`Adl.Int.mul_negSucc_negSucc`. Names are compared as complete structured names: `Adl.Nat.mul`
and `Adl.Int.mul` are distinct even though both end in `mul`. The file contains no goals.

## 2. Complete in-memory producer (Stage A)

After the complete additive prefix has landed on main, expose one producer
`generate_int_multiplicative(prefix)` that accepts the five exact B5 byte buffers and returns the
complete canonical PIF text. The function is a local preparation seam until all Stage A checks
below pass. It must not write or commit a partial or stable PIF artifact, add a CLI mode, register
a fixture route, or create pins/signatures.

Validate prefix shape before hashing any buffer. Preserve this public error precedence:

1. zero buffers: `MissingBasePrefix`;
2. more than the reader's 64-import cap: `TooManyImports`;
3. otherwise, the first empty buffer: `EmptyPrefixFile { index }`;
4. otherwise, a count other than five: `WrongMultiplicativePrefixLength { count, expected: 5 }`;
5. only a valid five-buffer shape is hashed and emitted.

Tests cover the precedence at each boundary, including 65 buffers with an empty member and both
four- and six-buffer prefixes with an empty member. Five nonempty opaque buffers are a positive shape case;
the producer hashes bytes and does not claim to parse or validate arbitrary preceding files. A
separate reader control supplies a real B5 prefix in the wrong order and requires
`ImportMismatch` against the canonical preceding environment.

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

The Nat recursion is on its second operand and fixes the first operand in the step. Both
definitions use the structural kernel recursors specified by VER33 §5.5. The signed recursion
follows the four `Int.ofNat`/`Int.negSucc` cases. Mixed signs use the already defined
`Adl.Int.neg`; two negative operands produce a positive Nat product. Source-level `Nat * Nat`
continues to widen both operands to `Int` and returns `Int`; `Adl.Nat.mul` is only the internal
helper for `Adl.Int.mul`.

## 4. Independent kernel acceptance (Stage A)

Build each of the six expected universal equation types independently from the producer's term
builder, using a separate writer and the complete B6 environment. Load the generated file with the
real PIF reader, assert the exact eight-name inventory and declaration kinds above, and require an
empty transitive axiom footprint for every equation theorem. Also require the printer/reader
round-trip and that the generated file introduces no goals or axioms.

Use eight distinct accepted probes with full qualified names, and assert the actual decoded file
contains exactly those eight unique full-name records. The separate expected-type proof
file imports all six files in `[prelude, core, Nat, Int, additive, multiplicative]` order and uses
only the six real equation theorem constants as evidence; it must not reuse the five-file prefix
or derive expected propositions with production helpers.

Ground checks cover `1 * 0 = 0`, `0 * (-3) = 0`, negative zero, `(-2) * (-3) = 6`, and both
mixed-sign directions. Include well-typed but false Nat and Int constructor-equation propositions
with their original reflexivity evidence; the reader must return `PifError::Kernel(KernelError::TypeMismatch { .. })`. A parse error,
malformed shape, import error, or other kernel failure does not satisfy this control.

## 5. Fixture and CLI publication (Stage B)

Only after Stage A is reviewed, commit the single 175-line, 3,487-byte fixture
`code/specs/data/pif/adl-int-multiplicative.pif`, with SHA-256
`0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0`. It must be the exact
Stage A output for the five B5 fixture bytes. The real CLI form is:

```text
adl-prelude --int-multiplicative <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> <adl-int-additive.pif>
```

Require the real binary to emit the fixture byte-for-byte from those five files. Wrong operand
counts must exit with usage status 2 and empty stdout before reading operands. Preserve prior modes
and the one-file legacy path. A recognized
mode token with the wrong arity is a usage error; an explicit relative path such as
`./--int-multiplicative` remains a legacy file input, and unknown bare names remain legacy inputs.
Do not reserve future mode names before those modes are introduced. Route the new fixture as the
sixth ADL PIF input in the Go build-tool consumer registry and test the actual canonical path plus
lookalike paths. Do not alter preceding fixture bytes or unrelated registries.

## 6. Boundaries

The multiplicative layer adds only the two definitions and six immediate equations. It adds no
commutativity/associativity theorem, other algebraic law, proof-side Claim, trust upgrade, allow-list
entry, signature, certificate, or G4 evidence. ADL-008a laws and any longer signed prefix remain
separate work. Stage A may use the reviewed B5 candidate bytes locally, but implementation
publication requires the additive prefix to be on main and a fresh exact-prefix validation.

# VER04w — Warrant `Bits<N>` and the hardware profile (WX-HW)

**Status:** Slices 1 to 5 are implemented: the specification (slice 1), the
`profile hardware` header, the `Bits<N>` type and the lane gate in the parser
(slice 2), the checker, `src/bits.rs` and the fixture corpus (slice 3), the
evaluator, `EvalValue::Bits` and the first hardware document (slice 4), and the
bit-blaster `warrant-bitblast` with its differential (slice 5).
Slice 6 (aggregates) moved to #20811 as its first slice (decided at the slice 5
review; see 14 and 16.2) and is now specified in
[VER04y](VER04y-warrant-machine-refines.md) section 3 (records and tuples of
`Bits<N>`, `set`, flattening). It is the
normative text for the first slice of GitHub issue #20810
(`Bits<N>`, the first of the three Warrant features that ING00 section 5 says
the Ingot chip family needs). The implementation slices of #20810 are 2 to 5; slice 6 belongs to #20811 (section 14).
Every code line number in this document was read from `origin/main` at
`45d01dd04b8` (2026-12-13) and is a pointer, not a promise: a slice that finds a
line moved updates the pointer in its own PR. Claims about what a crate does are
"from reading" unless a test is named.

**Revision.** 2026-12-13: consistency review applied (S1-S7). The `Backend`
trait gained provided methods for every derived operator and lost `input`
(8.2); shift counts, bit indices and every static argument must be integer
literals (3.5, 4.2); one width rule gives W0811 everywhere (4.2); the vacuity
guard and the mutant-killing rule were made precise (13.3); the `2^64` and
`2^70` examples became `4294967296` and `18446744073709551615`, because a
literal is a `u64`.
2026-12-13: security review applied (F1–F5): the lane gate refuses by default
and hardware is an explicit opt-in (9.1); a lowering node budget `max_lower_nodes`
(8.4, 12); range checks before narrowing (4.2); edge behaviour of the provided
backend methods (8.2); reserved names refused (3.6). 2026-12-13: security re-review applied (G1: one lowering depth counter across calls; W0813 detail strings; infallible constructors refuse on first fallible call; primitive preconditions documented; reserved names cover constructors and types).

**Numbering note.** The design memo for this work asked for the identifier
`VER04v`. That identifier was taken on `origin/main` by
[VER04v](VER04v-warrant-guardian-byte-capture.md) (merged as #21379) while the
memo was being written. This document is therefore **VER04w**, the next free
letter. Every earlier reference to "VER04v" in the issue, the memo or the commit
history of this branch means this document.

**Parent:** [VER04 sections 2 to 8](VER04-warrant-language.md),
[VER04d](VER04d-warrant-type-system.md) (types and the W03 family),
[VER04h](VER04h-warrant-derived-evidence.md) (domains, budget, labels),
[VER04i](VER04i-polyglot-warrant-evidence.md) (the diagnostic-code registry,
section 2.6.1, which this document extends),
[VER04j](VER04j-warrant-v1-extensions.md) (the `v1` header, fixed-width types,
WX-B bitwise, WX-C shifts),
[VER04o](VER04o-warrant-collections-generics.md) (section 6.8: no arithmetic in
types),
[VER33](VER33-warrant-algorithm-definition-language.md) (the `profile` clause,
the pattern this document copies),
[ING00](ING00-ingot-cpu-family.md) (section 5: the `hardware` profile),
[VER10](VER10-bit-blasting.md) (the circuit semantics, section 9.2 "F1").

**What this document does not edit.** It does not change
`code/grammars/warrant/`, the syntax corpus
`code/specs/fixtures/warrant-syntax-v1/cases.json`, any Python or TypeScript
package, or any Rust source. It adds rows to the registry in VER04i section
2.6.1 and a one-line pointer in ING00 section 5 and VER04 section 10.

## 0. Why this exists

The Ingot chips (ING00) are small CPUs whose state is a handful of registers a
few bits wide: a 4-bit accumulator, a 12-bit program counter, a carry flag. The
plan for them is to write the *architecture* once as a Warrant document, run
that document as a program (the evaluator), turn the same document into a
circuit (the bit-blaster), and later prove that a gate-level netlist refines it
(issues #20811 and #20812). Warrant today has no type for a value that is
"exactly 12 bits, wrapping". It has `Int` and `Nat` (unbounded), the eight
fixed-width integers `U8..I64`, and `Bytes<N>`. None of these is a bit-vector:
a `U8` is a value in a range, and there is no `U12`, no `extract`, no `concat`.

This document adds one type and a small set of operations on it, and it does so
under four constraints.

1. **Opt-in.** A document says `warrant NAME v1 profile hardware`. A document
   without that clause means exactly what it meant before, byte for byte. This
   is the pattern VER33 used for `profile algorithm`.
2. **Rust lane only.** Only the Rust `warrant-grammar` parser, checker and
   evaluator, plus one new Rust crate (`warrant-bitblast`), understand it. Every
   other lane already refuses the header (section 9), and this document makes
   the Rust lanes that are *not* the hardware lane refuse it too, with one
   named diagnostic. That keeps the digest-equal cross-lane guarantee of the
   Warrant corpus intact, which is exactly what ING00 section 5 requires:
   "every other Warrant lane rejects such a document with a clear diagnostic
   instead of silently ignoring a claim it cannot check."
3. **Nothing implicit.** No width inference, no implicit conversion in either
   direction, no operator that has two meanings.
4. **The two meanings agree, and we say how we know.** The evaluator and the
   bit-blaster compute one function. Section 8 states the argument, and
   section 13 states which part of it is a test and what the test is called.

| Added | Where |
|---|---|
| type `Bits<N>`, `1 <= N <= 16`, `N` a literal | 3.2, 3.3 |
| literal `bits<N>(k)`; no inference | 3.4 |
| `+ - == != < <= > >=`, `if`, `bit_and bit_or bit_xor bit_not shl shr sar`, `extract concat zext sext bit to_nat to_bits` | 3.5, 5 |
| `profile hardware` header clause and the gate | 2, 9 |
| refusals by name: `*`, division, variable shifts, rotates, signed order, negation | 6 |
| diagnostics W0808 to W0813 | 4.2 |
| evaluator semantics (`src/bits.rs`) | 7 |
| bit-blast semantics (`warrant-bitblast`) and the agreement argument | 8 |
| limits | 12 |
| differential, mutation and hostile test plan | 13 |

## 1. Decisions of record

### 1.1 Owner decisions (2026-12-13)

These override the design memo wherever they differ.

1. **The maximum width is 16.** `1 <= N <= 16`. The memo proposed 32. Section
   3.3 justifies 16 from need, and every bound that depended on 32 is restated
   for 16 in this document (the width cap, the `concat` result, the `zext` and
   `sext` targets, the exhaustive-test thresholds, the shift-count and
   bit-index tests, the hostile cases).
2. **"Generator" in issue #20810 means the bit-blast generator.** The VER04h
   evidence generator and the L0 harness generator *refuse* a hardware-profile
   document, with the lane diagnostic of section 9.
3. **Other lanes keep their existing refusal of unknown profiles for now.**
   TypeScript raises `UnsupportedProfile` and the Python oracle says "the only
   profile is `algorithm`". Both already refuse a `profile hardware` header.
   Aligning their wording with the Rust W0809 text is a follow-up issue,
   #21391.
4. **Deferred:** the `x[hi:lo]` bracket sugar and `0b` binary literals
   (section 16.1).
5. **The Ingot-4 Warrant machine is written at `W = 12` only** (section 15.3).

### 1.2 Departures from the design memo

| Memo said | This document says | Why |
|---|---|---|
| `N <= 32` | `N <= 16` | owner decision 1 |
| spec file `VER04v-warrant-bits.md` | `VER04w-warrant-bits.md` | `VER04v` is taken on `origin/main` |
| lowering depth default 64, ceiling 128 | default 64, ceiling 64 | the evaluator's depth limit is 64; a circuit builder that accepts what the evaluator refuses would let the two sides disagree about which models exist |
| `max_input_bits` ceiling 256 | ceiling 160 | Ingot-4 needs 137 (section 12); 160 is 137 rounded up to a multiple of 32; "tightened to need" |
| three open questions about width and wording | none of those remain open | decided by the owner; section 16 lists only what is left |

## 2. The profile header clause

The Rust parser already accepts an optional clause after the version word:

```text
warrant NAME v1 profile algorithm      -- VER33, implemented
warrant NAME v1 profile hardware       -- this document
```

`parse_profile_clause` (`warrant-grammar/src/parser.rs:993`) accepts only
`algorithm` today; any other name is W0801 (`:1003-1009`), and a profile
requires `v1`. This document adds one accepted name, `hardware`, and one
`Profile` variant, `Profile::Hardware`. Nothing else about the clause changes:
it is still at most one clause, still requires `v1`, and `pure` is still the
absence of a clause and is never spelled.

**The grammar files do not change.** `profile` takes a `NAME`, and `hardware` is
a `NAME`, so `code/grammars/warrant/warrant.grammar`, `warrant.tokens`, the
syntax corpus and the `.tokens`/`.grammar` hash pins stay byte-identical. A
slice that finds it needs to edit one of them has found a mistake in this
document and must stop. (The lesson behind this rule: the syntax corpus is read
by the guarded Rust parser, two TypeScript parsers and a hard-coded case count,
so a grammar change is a four-lane change.)

**A profile selects a rule set, not a different language.** In a hardware
document every v1 form that section 4.3 does not exclude means what it always
meant. `Profile::Hardware` is one more enum variant, not a new field on
`WarrantFile`, so the pinned v0 `Debug` hashes do not move.

## 3. Surface syntax

### 3.1 A complete example

```text
warrant nibble_alu v1 profile hardware
  model Nibble = Bits<4>

  -- 4-bit add with carry in and carry out: a 5-bit sum, then split.
  model add_c(a: Nibble, b: Nibble, cin: Bool) -> Bits<5> = zext<5>(a) + zext<5>(b) + (if cin then bits<5>(1) else bits<5>(0))

  model sum_of(a: Nibble, b: Nibble, cin: Bool) -> Nibble = extract<3,0>(add_c(a, b, cin))
  model carry_of(a: Nibble, b: Nibble, cin: Bool) -> Bool = bit(add_c(a, b, cin), 4)

  example add_r3:   -- 9 + 8 + carry 1 = 18 = 1 0010
    sum_of(bits<4>(9), bits<4>(8), true) == bits<4>(2) and carry_of(bits<4>(9), bits<4>(8), true)
```

Walk the arithmetic once, because the whole profile is this idea repeated:
`zext<5>` widens each nibble to 5 bits so the sum cannot wrap (9 + 8 + 1 = 18
fits in 5 bits, 18 < 32); `extract<3,0>` keeps the low four bits (18 mod 16 =
2); `bit(_, 4)` reads the fifth bit, the carry (18 >= 16, so bit 4 is set).

### 3.2 The type

`Bits<N>` is written with the angle brackets of `Bytes<N>`. `N` must be an
integer literal in `1..=16`. A name (`Bits<W>`), a literal outside that range,
or a missing argument (`Bits` alone) is **W0811**; the full rule, and the
tokens the parser itself rejects first, are in 4.2. A name for a width is given
by the existing alias form: `model Pc = Bits<12>`.

**`N` is a literal, not a const generic.** Reasons: static parameters exist only
on `op` declarations (`operation = "op" NAME [ LT static_parameters GT ]` in
`warrant.grammar`), not on models, and a hardware document has no `op` (4.3);
VER04o section 6.8 item 6 forbids arithmetic in types (`Bytes<N + 1>` is
refused) while `concat` needs `A + B`; and a literal width lets the checker
decide every width rule without a solver. Aliases cover readability.

`Bits<N>` and `Bool` are different types. `bit(x, 0)` takes you one way;
`if c then bits<1>(1) else bits<1>(0)` the other.

### 3.3 The width cap, and why it is 16

`MAX_BITS_WIDTH = 16`. `Bits<0>` and `Bits<17>` and above are W0811.

The cap is justified from what the planned chips need, not from a power of two.

| Need | Widest value | Source |
|---|---|---|
| Ingot-4 state fields: accumulator, carry, register file entries, stack entries, program counter | 12 bits (the architectural PC; the model runs at `W = 12`) | `ingot4-isa/src/state.rs:56-67`; `W` is `8..=12` at run time (`src/lib.rs:63-66`) |
| Ingot-8, an 8008 subset | a 14-bit address | ING01 (`code/specs/ING01-ingot-scaling-roadmap.md:207`, PC row) |
| the planned GPU lanes | 8-bit lanes; 10-bit VGA pixel counters | the GPU lane plan (ING00 section 2.1); 10 bits counts 0 to 1023, enough for 640 columns |
| a two-byte fetch (`concat` of two bytes) | 16 bits | follows from 8 + 8 |

The largest need is therefore 14 for certain and 16 with a little room (a
16-bit fetch or a 16-bit address, both of which an Ingot-80 style chip uses).
A cap of 16 also keeps the arithmetic cheap to reason about: every value fits in
a `u32` with no wide intermediate (`a + b < 2^17`), an adder is at most 16 full
adders, and an exhaustive sweep of one full-width operand is 65,536 cases.

**Raising the cap is a one-constant change.** When a chip needs more (the
20-bit address of an 8086-style chip, or 32 for a 32-bit rung), the change is
one constant in `src/bits.rs`, the sentence in this section, and the restated
bounds of section 12 and 13. Raising a cap later is compatible with every
document accepted before it; lowering one is not, which is why the cap starts
at need and not at a round number. The implementing slices write each limit
that depends on the width (the `concat` result, the `zext` and `sext` targets,
the exhaustive threshold) as a function of `MAX_BITS_WIDTH`, never as the
literal 16.

### 3.4 Literals

`bits<N>(k)`: `k` is an unsuffixed decimal or lowercase-hex literal token with
`0 <= k < 2^N`. The form already parses: `Expression::Reference { widths, args }`
(`parser.rs:573-578`) covers `name<static>(args)`, with the lookahead
`is_widths_ahead` (`:911`, used at `:2693-2737`). Out of range is **W0301** (a
literal never reduces: the WX-B rule of VER04j 2.2).

There is no suffix form: `9b4` would need a new token and `b` is a hex digit.
There is **no width inference, ever**: an unsuffixed `INT` is `Int` (or `Nat`
where `Nat` is expected), never `Bits`. So with `a: Bits<4>`, the expression
`a + 1` is W0301, by the same rule as `U8 + Int` (VER04j 2.3: no implicit
conversion in either direction).

| Text | Result |
|---|---|
| `bits<4>(9)` | the 4-bit value 9 (`1001`) |
| `bits<4>(0xf)` | 15 (`1111`) |
| `bits<4>(16)` | W0301: 16 needs 5 bits |
| `bits<16>(65535)` | the largest 16-bit value |
| `bits<16>(65536)` | W0301 |
| `bits<17>(0)` | W0811: width above the cap |

### 3.5 Operations

`a, b: Bits<N>`; `c: Bool`; `n, i`: `Nat`. Every operation is total: it returns a
value for every input, with no `Option` and no trap. Operations reuse existing
tokens and the existing `name<static>(args)` call form, so no new token is
needed.

| Form | Operands | Result |
|---|---|---|
| `a + b`, `a - b` | same `N` | `Bits<N>` |
| `bit_and(a, b)`, `bit_or(a, b)`, `bit_xor(a, b)` | same `N` | `Bits<N>` |
| `bit_not(a)` | | `Bits<N>` |
| `shl(a, n)`, `shr(a, n)`, `sar(a, n)` | `n`: a `Nat` **literal** | `Bits<N>` |
| `a == b`, `a != b` | same `N` | `Bool` |
| `a < b`, `a <= b`, `a > b`, `a >= b` | same `N` | `Bool`, **unsigned** |
| `if c then a else b` | same `N` | `Bits<N>` |
| `extract<hi,lo>(a)` | literals in `0..=15`, `lo <= hi < N` | `Bits<hi-lo+1>` |
| `concat(a, b)` | `a: Bits<A>`, `b: Bits<B>`, `A + B <= 16` | `Bits<A+B>`; `a` is the **high** part |
| `zext<M>(a)`, `sext<M>(a)` | literal `M` in `1..=16`, `N <= M` | `Bits<M>`; `M` is the **target** width |
| `bit(a, i)` | `i`: a `Nat` **literal** | `Bool`; `false` for `i >= N` |
| `to_nat(a)` | | `Nat`, the unsigned value |
| `to_bits<N>(x)` | `x`: `Nat`, `Int` or any of the eight fixed types | `Bits<N>`, the value modulo `2^N` |

Notes.

- **Shift counts and bit indices are `Nat` literals.** The checker does no
  constant folding (there is none in `checker.rs`), so in v1 a shift count, a
  bit index, an `extract` bound or any other static count must be an integer
  literal; anything else is W0811 (4.2). A literal larger than `N` is fine and
  means what 5.1 says. `sar` is
  admitted on `Bits` although it is refused on the unsigned fixed types: a
  `Bits` value has no signedness, so the operator names the interpretation.
  The count is typed `Nat`, as WX-C types shift counts (VER04j 3.2).
- **Existing built-ins are overloaded by operand type**, the precedent being
  `rem` on `U` versus `Int` (VER04j 2.3). `V1_FUNCTIONS` (`checker.rs:69`) keeps
  its names; `concat` (`checker.rs:2837`, today on `Bytes`) gains a `Bits` arm.
- **Conversions to the fixed types** compose from what exists:
  `wrap<U8>(to_nat(x))`. `wrap<Bits<4>>(x)` cannot be written because a static
  argument is `INT | NAME`; hence the separate `to_bits<N>`.

### 3.6 Reserved names

`bits`, `to_bits`, `extract`, `zext`, `sext` and `set` are reserved **only inside a
document that declares `profile hardware`** (`set` is the record-update form of
VER04y 3.5; VER04y section 16, #21626). A pure v1 document may keep using
them as its own model names, so no existing document changes meaning. A slice-3
test pins this (a pure v1 document that names a model `extract` still checks).

In a hardware document, a user **model**, **binding** (a parameter, a
quantifier binder or a pattern binder; Warrant has no `let`),
**variant constructor**, **record or variant type**, or **error type or error
case** whose name is one of the six is refused with **W0810**
("name reserved by the hardware profile"), with a span on the name. The parser's
existing `DuplicateName` (`W0201`, `parser.rs:106`) does not apply: it fires on
two declarations of one name, and the builtin forms are not declarations, so
there is nothing to collide with. Without this rule the name would shadow the
builtin or be shadowed by it, and a reader could not tell which `extract` ran.

## 4. Typing rules and diagnostics

### 4.1 Where each check lives

Width checking is entirely in the checker and needs no solver, because every
width is a literal. A check that fails is reported with the code below and a
span on the offending token, with one exception: a width or static argument
that the *checker* refuses (W0811 for `zext<M>`, `sext<M>`, `to_bits<N>`,
`extract<hi,lo>`, `bits<N>(k)`, a shift count or a bit index) is reported on the
span of the whole call. The AST's `Width` (`Literal(u64)` or `Named(&str)`) carries
no span of its own, and giving it one would change a public type for no gain; a
`Bits<N>` *type* is checked by the parser, which does span the width token. All of
these are decided before evaluation or
bit-blasting, so neither downstream stage ever sees an ill-typed expression.

### 4.2 The rules, with their codes

| Rule | Refusal | Code |
|---|---|---|
| `Bits<` appears in a document with no `profile hardware` | construct needs the profile | **W0808** |
| a written width or static argument outside `1..=16`, or not an integer literal: `Bits<N>`, `bits<N>(k)`'s `N`, `zext<M>`, `sext<M>`, `to_bits<N>`; a name (`Bits<W>`) used as a static argument; `Bits` with no argument | bad width or static argument | **W0811** |
| `extract<hi,lo>` bound not an integer literal in `0..=15` (an index, so 0 is allowed) | bad static argument | **W0811** |
| a shift count (`shl`, `shr`, `sar`) or a `bit` index that is not an integer literal | no constant folding in v1 | **W0811** |
| `Bits<4`, `Bits<4,4>`, `Bits<>`, `Bits<-1>`, `Bits<Bits<4>>`, or a number above `u64::MAX` as a width | malformed generic | the existing parse error (`ParserErrorKind::UnexpectedToken`, code `W0001`), raised by `parse_width` (`parser.rs:2054`) and `expect_symbol(">")` in the type parser (`:1953`), exactly as for `Bytes<..>` |
| `Bits<0x4>`, `Bits<4u8>` | the width token is read as for `Bytes<..>`: a hexadecimal or suffixed literal is not an integer width | the existing parse error (`W0001`) |
| `Bits<004>` | leading zeros are the same width as for `Bytes<004>` | accepted as `Bits<4>` |
| `bits<N>(k)` with `k >= 2^N`, or `k` not a literal | out of range | W0301 |
| operands of `+ - == != < <= > >=`, `bit_and`, `bit_or`, `bit_xor` of different widths | width mismatch | W0301 |
| `if c then a else b` with arms of different widths, or `c` not `Bool` | width or type mismatch | W0301 |
| `Bits` mixed with `Int`, `Nat`, a fixed type or `Bool` in an operator | no implicit conversion | W0301 |
| `extract<hi,lo>` with `hi < lo` or `hi >= N` | range relation | W0301 |
| `concat(a, b)` with `A + B > 16` | result too wide | W0301 |
| `zext<M>` or `sext<M>` with `M < N` | narrowing | W0301 |
| a wrong number of static arguments or operands: `bits<4,4>(1)`, `bits(1)`, `bits<4>()`, `extract<0>(a)`, `zext<8>(a, b)` | arity | W0301 (`ArityMismatch`, as for every other built-in) |
| a `Bits` type in an AST whose profile is not `hardware` (the `profile` field is public, so a hardware AST can be relabelled) | the checker's own gate | **W0808** |
| an AST with `profile hardware` whose `version` is not `v1` (both fields are public; the parser refuses the header, section 2) | a profile requires `v1` | W0801 (the existing "profile on a v0 document" case) |
| a construct the profile does not admit (section 4.3) | not in the profile | **W0810** |
| a model leaves the blastable fragment (section 8.4) | not bit-blastable | **W0812** |
| the circuit exceeds a budget (section 12) | budget exhausted | **W0813** |
| an operator of section 6 on `Bits` | excluded by name | W0301 |
| any hardware document, in a lane that is not the hardware lane | lane gate | **W0809** |

**The one width rule.** A width or static argument that is *written* in the
source, and is outside its range or is not an integer literal, is W0811
wherever it appears. A *relation* between widths that are each valid (mismatched
operand widths, `hi < lo`, `hi >= N`, `M < N` for `zext` and `sext`, a `concat`
result over 16) is W0301. The ranges are `1..=16` for widths and target widths,
`0..=15` for `extract` bounds; shift counts and bit indices have no range (any
`u64` literal is accepted and means what 5.1 says) but must be literals.
`Bits` with no argument is W0811 (the width is missing); a malformed generic
that the parser cannot form into a width at all is the existing parse error,
the same for `Bytes<..>`.

**No narrowing before the range check (normative).** Every width, static
argument, literal value, shift count and bit index is range-checked, or clamped,
as a `u64`, the type the parser produces, **before** any narrowing to `u32` or
`usize`. Narrowing uses `u32::try_from` (or `usize::try_from`) and a failure is
the code of the rule being checked, never `as`: `as` truncates, so a width of
`4294967297` would become `1` and pass. This holds in the checker, the
evaluator, `bits.rs` and the lowering alike.

**Precedence.** The profile gate runs before width checking. `Bits<17>` in a
document without `profile hardware` is therefore **W0808**, not W0811; the same
text in a hardware document is W0811.

W0301 keeps its existing meaning, "type, arity or width", so no existing
diagnostic changes. The six new codes are the profile's own.

### 4.3 What a hardware document may contain (W0810)

A hardware document is a **model file**: models (including aliases), records,
variants, `example` and claim declarations over models. W0810 refuses, by name,
the declarations and clauses that make a document into a binding, a harness or a
corpus source: `op`, `inout`, `fresh`, `vectors`, `ensures`, `driver`, `input`,
`bound`, `labels`, and the types `F32` and `F64`. W0810 is decided on
**declarations and clauses**, not by scanning for the word anywhere, so a record
field or a model named `driver` is not refused. The scan follows the pattern of
`refuse_outside_algorithm_profile` (`parser.rs:1034`, W0802 to W0805) and its AST
form `check_algorithm_profile` (`checker.rs:4405`).

W0810 is what keeps a hardware document out of every binding, harness and corpus
by construction: those are all built from `op`s, bindings and `corpus.profile`,
and a hardware document has none. `assume` stays available, so a later claim can
name a netlist digest (section 15) without a new header form.

### 4.4 The diagnostic registry

The registry is VER04i section 2.6.1 ("Diagnostic codes"). This document adds:

| Code | Raised by | Meaning |
|---|---|---|
| `W0808` | parsing, checking | a hardware construct (`Bits<..>`) in a document that did not declare `profile hardware`; the checker raises it too, for a `Bits` type in an AST whose `profile` is not `hardware` (4.2) |
| `W0809` | every non-hardware Rust entry point | unsupported in this lane (section 9; exact text in 9.2) |
| `W0810` | parsing, checking | a construct the hardware profile does not admit (4.3) |
| `W0811` | checking | a written width or static argument outside its range or not an integer literal (4.2) |
| `W0812` | bit-blasting | not bit-blastable: the expression leaves the `Bool`/`Bits` fragment (8.4) |
| `W0813` | bit-blasting | bit-blast budget exhausted (AND gates, input bits, lowering nodes or lowering depth, section 12) |

`W0814` to `W0819` were reserved for #20811 (`machine` and `refines`) and are
assigned to [VER04y](VER04y-warrant-machine-refines.md) section 8, which also
takes `W0820` and `W0821` and so extends the reservation. Nothing in this
document assigns any of the eight. The next specification that needs a code
takes from `W0822`.

## 5. The operator table

### 5.1 One table, three columns

A `Bits<N>` value is an integer `v` with `0 <= v < 2^N`. Bit `i` is
`floor(v / 2^i) mod 2`; bit 0 is the least significant. `sgn(v) = v - 2^N` if
bit `N-1` is set, else `v` (the two's-complement reading).

The three right-hand columns are three descriptions of one function: the SMT-LIB
QF_BV term, the value (the integer semantics the evaluator computes), and the
`bit-blaster` call. Worked values use `N = 4` unless stated.

| Warrant | SMT-LIB QF_BV | Value | `bit-blaster` | Worked |
|---|---|---|---|---|
| `bits<N>(k)` | `(_ bvk N)` | `k` | `BitVec::constant(N, k)` | `bits<4>(9)` = 9 = `1001` |
| `a + b` | `(bvadd a b)` | `(a + b) mod 2^N` | `bv::add` | `9 + 8` = 17 mod 16 = 1 |
| `a - b` | `(bvsub a b)` | `(a - b) mod 2^N` | `bv::sub` | `3 - 5` = -2 mod 16 = 14 |
| `bit_and`, `bit_or`, `bit_xor` | `bvand`, `bvor`, `bvxor` | per bit | `bv::and`, `or`, `xor` | `1100 and 1010` = `1000` (8); `or` = `1110` (14); `xor` = `0110` (6) |
| `bit_not(a)` | `(bvnot a)` | `2^N - 1 - a` | `bv::not` | `bit_not(0101)` = `1010` = 10 |
| `shl(a, n)`, `n < N` | `(bvshl a (_ bvn N))` | `(a * 2^n) mod 2^N` | `bv::shl_const(a, n)` | `shl(1001, 1)` = 18 mod 16 = 2 |
| `shl(a, n)`, `n >= N` | `(_ bv0 N)` | `0` | same call | `shl(1001, 4)` = 0; `shl(1001, 70)` = 0; `shl(1001, 4294967296)` = 0 |
| `shr(a, n)`, `n < N` | `(bvlshr a (_ bvn N))` | `floor(a / 2^n)` | `bv::lshr_const(a, n)` | `shr(1001, 1)` = 4 |
| `shr(a, n)`, `n >= N` | `(_ bv0 N)` | `0` | same call | `shr(1001, 4)` = 0 |
| `sar(a, n)` | `(bvashr a (_ bvm N))`, `m = min(n, N-1)` | `floor(sgn(a) / 2^m) mod 2^N` | `bv::ashr_const(a, n)` | `sar(1001, 1)`: sgn = -7, floor(-7/2) = -4, mod 16 = 12 (`1100`) |
| `sar(a, n)`, `n >= N` | same, `m = N-1` | `0` if top bit clear, else `2^N - 1` | same call | `sar(1001, 9)`: m = 3, floor(-7/8) = -1, mod 16 = 15; `sar(0110, 5)` = 0 |
| `sar` at `N = 1` | `m = 0` | `a` | same call | `sar(bits<1>(1), 5)`: m = 0, sgn = -1, -1 mod 2 = 1; `sar(bits<1>(0), 5)` = 0 |
| `a == b`, `a != b` | `(= a b)`, `(distinct a b)` | | `bv::eq`, its complement | `1001 == 1001` true |
| `a < b`, `<=`, `>`, `>=` | `bvult`, `bvule`, `bvugt`, `bvuge` | unsigned order | `bv::ult`, `ule`, `ugt`, `uge` | `3 < 12` true; `1001 < 0011` false (9 > 3, unsigned) |
| `if c then a else b` | `(ite c a b)` | | `bv::ite` | `if true then 9 else 3` = 9 |
| `extract<hi,lo>(a)` | `((_ extract hi lo) a)` | `floor(a / 2^lo) mod 2^(hi-lo+1)` | `bv::extract(a, hi, lo)` | `extract<2,1>(1011)` = floor(11/2) = 5, mod 4 = 1 (`01`) |
| `concat(a, b)` | `(concat a b)` | `a * 2^B + b` | `bv::concat(a, b)` | `concat(bits<2>(2), bits<3>(5))` = 2 * 8 + 5 = 21: `Bits<5>` `10101` |
| `zext<M>(a)` | `((_ zero_extend M-N) a)` | `a` | `bv::zext(a, M - N)` | `zext<8>(1001)` = 9; `zext<4>` of 4 bits = `a` |
| `sext<M>(a)` | `((_ sign_extend M-N) a)` | `sgn(a) mod 2^M` | `bv::sext(a, M - N)` | `sext<8>(1001)`: sgn = -7, mod 256 = 249 (`11111001`) |
| `sext` from `N = 1` | same | `0` or `2^M - 1` | same call | `sext<4>(bits<1>(1))` = 15; `sext<4>(bits<1>(0))` = 0 |
| `bit(a, i)`, `i < N` | `(= ((_ extract i i) a) #b1)` | bit `i` | `a.bits[i]` | `bit(1001, 0)` true; `bit(1001, 1)` false; `bit(1001, 3)` true |
| `bit(a, i)`, `i >= N` | `false` | `false` | `Edge::FALSE` | `bit(1001, 4)` false; `bit(1001, 18446744073709551615)` false |
| `to_nat(a)` | `(bv2nat a)` | `a` | not blastable | `to_nat(1001)` = 9 |
| `to_bits<N>(x)` | `((_ int2bv N) x)` | `x mod 2^N`, Euclidean | literal `x` only | `to_bits<4>(19)` = 3; `to_bits<4>(-1)` = 15; `to_bits<4>(-17)` = 15 |

The `bit-blaster` column names the crate's public API as read from `origin/main`
(`src/bv.rs`: `constant :59`, `not and or xor :90-105`, `add :125`, `sub :130`,
`shl_const lshr_const ashr_const :156-168`, `eq :223`, `ult ule ugt uge
:230-245`, `ite :280`, `extract :376`, `concat :382`, `zext :387`, `sext :394`).
`BitVec` is least-significant-bit first (`:47`). Width mismatch and a bad
`extract` **panic** in that crate (`:79`, `:373-376`); the lowering therefore
checks every width itself first, and section 13.4 pins that a panic is
unreachable from source text.

### 5.2 Three traps

These are the three places where two correct-looking implementations disagree.
Each has a test (section 13.3).

1. **A shift count is not always a valid QF_BV constant.** For `N = 2` and
   `n = 5`, the term `(_ bv5 2)` is the constant 1 (5 mod 4), which shifts by
   *one*. The mapping therefore splits on `n < N` and never truncates a count;
   when `n >= N` the mapping is the constant zero (or, for `sar`, the clamp
   `m = N - 1`). `shl_const`, `lshr_const` and `ashr_const` take a `usize` and
   are already total past the width (`bv.rs:155-172`, test
   `huge_constant_shifts_are_total` at `:445`), and they agree with Warrant's
   existing total shifts (`fixed.rs:334-359`). A count is a `u64` literal
   (`Literal::Int` is a `u64`, `parser.rs:693`; `EvalValue::Nat` is a `u64`,
   `codegen.rs:270`), so the largest source count is `18446744073709551615`.
   The lowering **clamps** a count (or a bit index) larger than `N` to `N`
   before it is passed on, so no cast can truncate it: `4294967296` (the
   `u32` cast trap: `as u32` gives 0) and `18446744073709551615` (the `u64`
   maximum) are both "at least N", never a small number. The clamp keeps the
   result as 5.1 defines it, because every count of at least `N` has one
   result.
2. **`zext` and `sext` take the *target* width here and the *extra* width in
   `bit-blaster` and SMT-LIB.** `zext<8>(a)` on a 4-bit `a` is
   `bv::zext(a, 4)`, and `((_ zero_extend 4) a)`. The lowering computes
   `M - N` in exactly one place.
3. **`concat` puts its first argument high**, as SMT-LIB, `bv::concat(hi, lo)`
   and `BvDomain::concat` do. `warrant-ir`'s `sym::concat(low, high)`
   (`warrant-ir/src/sym.rs:61`) takes the *low* half first, the opposite of
   the other three. The lowering never calls the `warrant-ir` function.

A fourth, smaller point: `bit(a, i)` for `i >= N` is `false`, not a panic and not
an error, and is the one operation whose result is defined by a convention
rather than by an arithmetic identity; it matches the existing total behaviour
of `bit` on the fixed-width types.

### 5.3 Reserved mappings

Division, multiplication and variable shifts are not in the profile (section 6)
but each has a reserved QF_BV row, so adding one later is a table row and not a
redesign. `bit-blaster` already has the circuits.

| Excluded operation | Reserved QF_BV | Note |
|---|---|---|
| `a * b` | `bvmul` | wraps modulo `2^N`; quadratic in gates |
| `div`, `rem` on `Bits` | `bvudiv`, `bvurem` | SMT-LIB: `bvudiv a 0 = 2^N - 1`, `bvurem a 0 = a` |
| `shl(a, s)`, `s: Bits` | `bvshl a s` | the amount is itself a vector |
| `rotl`, `rotr` | `(_ rotate_left k)`, `(_ rotate_right k)` | constant `k` only |
| signed order | `bvslt bvsle bvsgt bvsge` | |
| unary minus | `bvneg` | |

## 6. Excluded operators

The v1 operator set is exactly what is derivable **by wiring** from the twelve
operations of `hw-proof`'s `BvDomain` (`src/domain.rs:134-170`). There are
twelve: `constant not and or xor add sub eq ult mux slice concat`. The trait
also has `width` (a query) and `fault` (error reporting), which are not
operations, and a provided `bit` (a `slice`). The v1 set adds the constant-shift,
extension and comparison forms that are wiring of those twelve. That property is what lets
#20811 run a Warrant machine unchanged in `hw-proof` (section 15). Everything
else is refused **by name**, never by silently failing to parse:

| Text | Code and message | Why excluded |
|---|---|---|
| `a * b` on `Bits` | W0301 "multiplication on Bits is not in the hardware profile" | no chip on the planned path multiplies; `BvDomain` has no `mul`; a multiplier is quadratic in gates |
| `div`, `rem`, `div_trunc`, `rem_trunc` on `Bits` | W0301 "division on Bits is not in the hardware profile" | Warrant division returns `Option` (`None` for a zero divisor); SMT-LIB `bvudiv a 0 = 2^N - 1`. Admitting it would create two meanings for one word |
| `shl`, `shr`, `sar` whose amount is a `Bits` value | W0301 "shift by a Bits amount is not in the hardware profile" | needs a barrel shifter; not in `BvDomain`; no need yet. This refusal **wins over** the W0811 "count must be a literal" rule of 3.5: a `Bits` count is not a literal either, and the message names the real reason. Any other non-literal count (a `Nat` parameter, `1 + 1`) is W0811 |
| `rotl`, `rotr`, `popcount`, `clz`, `ctz` on `Bits` | W0301 "<name> on Bits is not in the hardware profile" | no need. A rotate through carry is `concat` and `extract` (section 13.2) |
| unary `- a` | W0301 "negation on Bits is not in the hardware profile" | same rule as the unsigned fixed types: write `bits<N>(0) - a` |
| `<` and friends meaning *signed* order | not spelled; no token exists | the order operators are unsigned; the sign bit is `bit(a, N-1)` |

Each refusal has a negative fixture that asserts the code **and** the message,
so a later change that makes the operator "almost work" fails a test instead of
shipping a second meaning.

## 7. Evaluator semantics

A new module `warrant-grammar/src/bits.rs`, beside `src/fixed.rs`, is the single
host-independent definition used by the checker (range tests, constant folding)
and the evaluator. The ground evaluator (`Evaluator` at `codegen.rs:651`, `eval`
at `:931`, v1 calls at `:1750`) gains one enum variant,
`EvalValue::Bits { width: u32, value: u32 }`, with the invariant
`value < 2^width` (the canonical form, as `Fixed` at `codegen.rs:277` keeps its
value in range). Adding a **variant** and not a field is deliberate: it keeps
the pinned v0 `Debug` hashes still.

`fixed.rs` is the model for the sibling module, not a thing to extend:
`FixedTy` is a closed set of eight (`fixed.rs:50`) and is matched everywhere.

```text
mask(N) = (1u32 << N) - 1            N <= 16, so the shift is always defined
add     = (a + b) & mask             a, b < 2^16: a + b < 2^17, no u32 overflow
sub     = a.wrapping_sub(b) & mask
shl     = if n >= N { 0 } else { (a << n) & mask }      decided before any host shift
shr     = if n >= N { 0 } else { a >> n }
sar     = m = min(n, N-1) (computed in u64 before narrowing); fill = if top bit { mask & !(mask >> m) } else { 0 }; (a >> m) | fill
extract = (a >> lo) & mask(hi - lo + 1)
concat  = (a << B) | b               A + B <= 16, so the result fits
zext    = a
sext    = if top bit { a | (mask(M) & !mask(N)) } else { a }
bit     = if i >= N { false } else { (a >> i) & 1 == 1 }
```

Three consequences of the cap that the 32-bit design did not have: every value
and every intermediate fits a `u32`; the `u128` reference used by the tests
(section 13.1) is far wider than needed, which is the point of a reference; and
the host-shift guard "decide `n >= N` before shifting" still matters even though
`N <= 16`, because `n` is an arbitrary `Nat` and `a << n` with `n >= 32` is
undefined or panics in a host language.

Examples run in the ordinary way (`example` blocks evaluate their `Bool`
expression). Each node charges one work unit, as the fixed-width nodes do
(VER04j 2.5); the existing `CodegenLimits` (`codegen.rs:128`: depth 64, work
1,000,000) apply unchanged. A budget breach is the existing W0703.
Quantifiers remain refused (W0702, `codegen.rs:1163`). The evaluator runs the
whole language; the bit-blaster runs the fragment of 8.4.

## 8. Bit-blast semantics

### 8.1 The target is `bit-blaster`, not `hnl-aig`

`bit-blaster` (`Aig` plus `bv`) is where a *specification* becomes a circuit:
`hw-proof`'s `Symbolic` domain (`domain.rs:367`) and
`ingot4-isa::symbolic::bit_blast` (`symbolic.rs:145`) both build through
`bit_blaster::bv`. `hnl-aig` turns a *netlist* into a cut AIG
(`import(&FlatNetlist) -> CutAig`); it is the implementation side and has no
bit-vector builder. A Warrant model is a specification, so it goes the first
way, and in #20812 it meets the `hnl-aig` import of a netlist in a miter built
by `hw-proof`. `warrant-ir` is **not** reused: WIR is the implementation-side IR
(machine types only, memory and provenance), and routing a specification
through it would put the specification and the implementation on one code path.

### 8.2 The crate and the backend trait

A new crate `code/packages/rust/warrant-bitblast` depends on `warrant-grammar`
and `bit-blaster` only. `warrant-grammar` keeps its three dependencies
(`grammar-tools`, `test-bootstrap`, `sha256`), so no adopter's generated
evidence is disturbed. The lowering is written against a small trait whose shape
is `hw-proof`'s `BvDomain`, so #20811 can implement it for any `BvDomain`
without this crate depending on `hw-proof`:

```rust
/// What a lowering needs from a circuit builder. Booleans are 1-bit values.
/// The twelve primitives are BvDomain's operations (plus `width`); every
/// other method is PROVIDED, with a default body that is pure wiring of the
/// primitives. A backend may override any provided method.
pub trait Backend {
    type V: Clone;

    // ---- primitives (required) ----
    fn width(&self, a: &Self::V) -> u32;
    fn constant(&mut self, width: u32, value: u32) -> Self::V;  // u32: the evaluator's value type
    fn not(&mut self, a: &Self::V) -> Self::V;
    fn and(&mut self, a: &Self::V, b: &Self::V) -> Self::V;     // or, xor likewise
    fn add(&mut self, a: &Self::V, b: &Self::V) -> Self::V;     // sub likewise
    fn eq(&mut self, a: &Self::V, b: &Self::V) -> Self::V;      // ult likewise
    fn mux(&mut self, c: &Self::V, t: &Self::V, e: &Self::V) -> Self::V;
    fn slice(&mut self, a: &Self::V, hi: u32, lo: u32) -> Self::V;
    fn concat(&mut self, hi: &Self::V, lo: &Self::V) -> Self::V;

    // ---- provided (default = wiring of the primitives) ----
    fn ne(&mut self, a: &Self::V, b: &Self::V) -> Self::V;      // not(eq)
    fn ule(&mut self, a: &Self::V, b: &Self::V) -> Self::V;     // not(ult(b, a)); ugt, uge likewise
    fn implies(&mut self, a: &Self::V, b: &Self::V) -> Self::V; // or(not(a), b)
    fn extract(&mut self, a: &Self::V, hi: u32, lo: u32) -> Self::V;  // slice
    fn zext(&mut self, a: &Self::V, to: u32) -> Self::V;        // concat(constant(to-N, 0), a)
    fn sext(&mut self, a: &Self::V, to: u32) -> Self::V;        // concat of copies of the top bit
    fn shl_const(&mut self, a: &Self::V, n: u32) -> Self::V;    // n <= N after the lowering's clamp
    fn shr_const(&mut self, a: &Self::V, n: u32) -> Self::V;
    fn sar_const(&mut self, a: &Self::V, n: u32) -> Self::V;
    fn bit(&mut self, a: &Self::V, i: u32) -> Self::V;          // constant(1, 0) when i >= N
}

/// The lowering. It takes the model's parameters as ordinary arguments: the
/// CALLER supplies input values, exactly as `hw_proof::Machine::step` receives
/// `a: &[D::V]` (`hw-proof/src/refine.rs:198`). The trait has no `input`
/// method, because `BvDomain` has none.
pub fn lower<B: Backend>(b: &mut B, checked: &CheckedWarrantModule, model: &str,
                         args: &[B::V]) -> Result<B::V, BlastError>;

pub struct Blasted { pub aig: Aig, pub inputs: Vec<Port>, pub outputs: Vec<Port> }
pub struct Port { pub name: String, pub bits: BitVec }       // LSB first

pub fn blast_model(file: &WarrantFile<'_>, checked: &CheckedWarrantModule,
                   model: &str, limits: BlastLimits) -> Result<Blasted, BlastError>;
```

This signature is a **sketch** for slice 5 to confirm; the normative parts are
the dependency direction and the property below.

Every v1 operator is expressible in the primitives by wiring, and the default
bodies of the provided methods are that wiring: `ule` is `not ult` with swapped
arguments; a constant shift is `slice`, `concat` and `constant`; `sext` is
`concat` of copies of the top bit. This is the reason the operator set is what
it is (section 6), and it is the property #20811 depends on.

**Edge behaviour of the provided methods (normative).** Every default body
handles its edges explicitly, and no default ever builds a width-0 value or a
`slice` with `hi < lo`:

| Method | Edge | Result |
|---|---|---|
| `shl_const`, `shr_const` | `n == 0` | `a` |
| `shl_const`, `shr_const` | `n >= N` | `constant(N, 0)` |
| `sar_const` | `n >= N` | behaves as `n = N - 1` |
| `zext`, `sext` | `to == N` | `a` |
| `zext`, `sext` | `to < N` | returned error |

The count `n` is a `u64` at the lowering's call and is compared with `N` before
it is narrowed (4.2). A precondition breach through the public trait (`to < N`,
`hi < lo`, `hi >= N`, a width over 16, a width-0 request) is a **returned
error**: the provided methods return `Result<Self::V, BlastError>` (the
primitives stay infallible, as in `BvDomain`). It is never a `debug_assert!`
and never wrapping arithmetic, because both vanish or mislead in release. The
lowering never triggers the error for a checked document; the error exists so a
caller of the **provided methods** cannot reach a panic. The primitives keep
`BvDomain`'s infallible signatures and document their preconditions instead:
`slice` needs `lo <= hi < width`, and `constant` needs `1 <= width <= 16` and
`value < 2^width`. On the `bit-blaster` backend a direct caller who breaks one
reaches `bv::extract`'s `assert!` and panics. Source text cannot reach that
panic, because the lowering validates every width, bound and count first (4.2),
and the Panics row of 13.4 checks it.

**The `bit-blaster` backend** (the implementation `blast_model` uses) overrides
the provided methods with exactly the calls of the last column of 5.1, names
checked against `bit-blaster/src/bv.rs`: `ne` is the complement of `bv::eq`;
`ule`, `ugt`, `uge` are `bv::ule`, `bv::ugt`, `bv::uge`; `shl_const`,
`shr_const`, `sar_const` are `bv::shl_const`, `bv::lshr_const`,
`bv::ashr_const`; `extract` is `bv::extract`; `zext` and `sext` are `bv::zext`
and `bv::sext` with `extra = to - N`; `bit` is `a.bits[i]`, or `Edge::FALSE`
for `i >= N`. The comparison calls return an `Edge`, wrapped as a one-bit
`BitVec`. The primitives map to `BitVec::constant`, `bv::not`, `and`, `or`,
`xor`, `add`, `sub`, `eq`, `ult`, `ite`, `extract` and `concat`.
`blast_model` creates the input vectors itself with `BitVec::input`
(`bv.rs:54`) and passes them to `lower` as arguments.

**A `BvDomain` adapter** (`impl<D: BvDomain> Backend for DomainBackend<D>`, in
#20811) implements only the primitives and takes every default body, so it can
be written against a trait that has no `input`.
Port order is by name, never by position: parameters in declaration order, each
least-significant bit first. Tests and #20811 look ports up by name. A parameter
of aggregate type (VER04y 3.6) becomes one port per leaf, named
`<param>.<path>` (`s.pc`, `e.b1`), where `<path>` is the dot-joined canonical
leaf path; the lowering value type becomes `Val<V>` (`Leaf(V)` or
`Agg(Vec<Val<V>>)`), and everything except `eq` and `if` on an aggregate is
wiring.

### 8.3 The agreement argument

For every circuit operation `op`, every bit `i` and every input assignment `s`,
VER10 section 9.2 (F1) states:

```text
eval(op(a, b)[i], s) = bit i of [[op]](s(a), s(b))
```

where `[[op]]` is the QF_BV meaning, the middle columns of 5.1. The lowering
calls only `Backend` methods, one per Warrant form. The `bit-blaster` backend
implements each method with the call in the last column of 5.1 and nothing
else (8.2); a backend that takes the default bodies computes the same function
by wiring, and the differential test of section 13 runs both (13.3, item 6). The evaluator computes the same integer by section 7. So both
sides compute `[[e]]`, by structural induction on the expression `e`:

- constants and inputs agree by the least-significant-bit-first encoding;
- each operator preserves agreement, by F1 on the circuit side and by section 7
  on the evaluator side, because section 7 and the QF_BV column of 5.1 define one
  integer function.

The induction has **two premises that are code, not mathematics**: that section
7 is implemented as written, and that the lowering picks the right call with the
right argument order (the three traps of 5.2 are exactly the ways to get this
wrong). The differential test of section 13 is the check of those two premises.
**It is a test, and it is labelled as one.** It is not a proof (section 17).

The two sides share no arithmetic: the evaluator is `u32` arithmetic in
`bits.rs`; the circuit is `bv.rs`. That independence is the rule `hw-proof`
states for `Concrete` (`domain.rs:33-37`: its own adder, not the AIG's). It is
what gives agreement any meaning: two sides that call one adder agree by
construction.

### 8.4 The bit-blastable fragment

Blastable:

- parameters and results of type `Bool` or `Bits<N>`, and aggregates of them
  (tuples and records, the flat-able types of VER04y 3.2, with projection,
  construction, `set`, `==` and `if` over them, VER04y 3.6; `match` on an
  aggregate stays W0812);
- literals;
- the `Bool` operators `and`, `or`, `not`, `=>`, and `if`, and `==` and `!=`
  on `Bool`, where `Bool == Bool` is XNOR (`eq` on 1-bit values);
- every row of 5.1 except `to_nat` and a non-constant `to_bits`;
- calls to other models, which are **inlined** (models are already
  non-recursive, W0203), under the node budget below;
- a shift count or bit index, which is an integer **literal** by 4.2. The
  checker does no constant folding, so a non-literal count is already W0811
  and never reaches the blaster.

**Lowering work budget.** `max_ands` counts only AND gates. `not`, `extract`,
`concat`, `zext`, `sext`, constant shifts, `bit` and constants cost no ANDs
(they are wiring in `bit-blaster/src/bv.rs`), so a chain of inlined model calls
that double at each level could do exponential work while charging zero. The
lowering therefore also counts `max_lower_nodes` (12): **one unit per expression
node visited, the nodes of inlined bodies included, checked before the node is
lowered**. A breach is **W0813**. Memoizing an inlined call by (model, argument
identity) is a permitted optimisation; it does not replace the budget, because
a hostile chain can vary the arguments.

**Lowering depth.** The lowering keeps **one depth counter for the whole
lowering**, the same way the evaluator keeps one (`codegen.rs:826-838`,
`self.depth`). It is incremented on entering every node, including each call
boundary and every node of an inlined body, and decremented on leaving; an
inlined body is never lowered with a fresh counter. The counter is checked
before the node is lowered, and a breach (depth over 64) is **W0813** with the
detail "lowering depth". Without this, a straight chain of models that each
call the next once would recurse once per model while visiting only a few nodes
per model, staying far under `max_lower_nodes` until the native stack
overflowed, which aborts the process and cannot be caught.

Anything else is **W0812** and names the model and the construct. The evaluator
runs the whole language; the bit-blaster runs this fragment. A model that
evaluates but cannot be blasted is not an error in the evaluator: `to_nat` is the
standing example.

## 9. The lane gate

### 9.1 Mechanism

The opt-in is the header word, and the gate **refuses by default**. Three
layers:

1. **Header.** `profile hardware` sets `WarrantFile.profile =
   Profile::Hardware`. A document without it that writes `Bits<` gets W0808.
2. **Refuse by default, accept by explicit opt-in.** The ordinary public entry
   points of `warrant-grammar` (`parse_document`, `check_warrant`,
   `Evaluator::new` and every other public function that takes a
   `WarrantFile`) return **W0809** when the document is `Profile::Hardware`.
   Only a separate, explicitly named entry accepts it. The chosen design is
   separate entry points, not an options flag, so that a caller cannot enable
   hardware by a defaulted or forwarded struct field:

   ```rust
   /// parser.rs: parse_document returns W0809 (lane "rust-parse") for a
   /// hardware document; this one accepts it.
   pub fn parse_hardware_document(..) -> Result<WarrantFile<'_>, ParserError>;
   /// checker.rs
   pub fn check_hardware(file: &WarrantFile<'_>) -> Result<CheckedWarrantModule, CheckerError>;
   /// codegen.rs: Evaluator::new returns W0809 (lane "rust-eval").
   pub fn Evaluator::new_hardware(file: &WarrantFile<'_>, limits: CodegenLimits) -> Evaluator<'_>;
   ```

   `check_warrant` and `Evaluator::new` read `file.profile` and refuse when it
   is `Hardware` (lanes `rust-check`, `rust-eval`), so a hardware `WarrantFile`
   obtained any other way is still refused. `Evaluator::new` (`codegen.rs:672`)
   and `Checker::new` (`checker.rs:622`) are infallible today and keep their
   signatures: each records the refusal at construction, and its **first
   fallible call** (`check()`, every `eval*`) returns W0809 before doing any
   work. Slice 2 tests that no fallible call on such an object does anything
   but return W0809. The only callers of the `_hardware`
   entries are `warrant-bitblast` and the hardware tests. A forgotten or future
   entry point therefore **refuses** rather than accepts. `refuse_in_lane(file,
   lane) -> Result<(), LaneRefusal>` (in `parser.rs`) is the one shared check
   those entries call; the non-Rust-lane generators of 9.3 call it too.
3. **Exhaustiveness inside `warrant-grammar`.** `Type::Bits`, `TypeExpr::Bits`
   and `EvalValue::Bits` are new enum variants. Every `match` over `TypeExpr`,
   `Type` or `EvalValue` **in `warrant-grammar`'s own code** must be exhaustive,
   with no wildcard arm, so the compiler lists every site that needs a `Bits`
   arm (slice 2 enforced this for direct matches only: tuple-scrutinee
   matches, `if let` and `matches!` need a manual list, in section 14). Slice 2 audits the existing wildcards in `warrant-grammar` and removes
   them from those three enums. This is a statement about the crate's own code
   only. **Downstream crates are protected by the default refusal of layer 2,
   not by exhaustiveness**: a downstream wildcard arm (for example
   `_ => EvalValue::U8(bits as u8)` at `vos-model-sat/src/oracle.rs:265`)
   compiles unchanged, and that is acceptable only because a hardware document
   never reaches it.

"The Rust lane", for this document, means the `warrant-grammar` parser, checker
and evaluator `_hardware` entries plus `warrant-bitblast`. Slice 2 defines the
term in the crate documentation.

### 9.2 The exact diagnostic

```text
W0809 unsupported in this lane: this document uses the `hardware` profile, which only the Rust lane implements (lane: <lane-id>)
```

The middle clause is ING00 section 5's sentence, word for word. `<lane-id>` is
one of `rust-parse`, `rust-check`, `rust-eval`, `rust-l0`, `rust-evidence`,
`corpus-v1`, `corpus-v2`, `realizes-binding`, `rust-domain` (the domain
resolver: `DomainEnv`, `domain_of_type`, `resolve_binders`; added in slice 2
after review).

A header with extra words, such as `warrant m v1 profile hardware extra`, is not
a hardware document to the ordinary parser: `parse_document` returns **W0801**
(a bad `profile` clause) before the gate could answer W0809, so it is refused
all the same.

### 9.3 Who reads Warrant source, and what each does

| Reader | Today, on `warrant m v1 profile hardware` | After this work | Test |
|---|---|---|---|
| Rust ordinary `parse_document`, `check_warrant`, `Evaluator::new` | W0801 (`parser.rs:1003-1009`) | W0809, `rust-parse` / `rust-check` / `rust-eval` | `tests/hardware_lane_gate.rs` |
| Rust `parse_hardware_document`, `check_hardware`, `Evaluator::new_hardware` | W0801 | accepts | `tests/profile_hardware.rs` |
| Rust L0 generator (`compile_rust_l0_harness`, `compile_warrant_to_tfv`) | n/a | W0809, `rust-l0` | `tests/hardware_lane_gate.rs` |
| Rust evidence generator (`compile_rust_evidence_harness*`, `generate_evidence_harness*`) | n/a | W0809, `rust-evidence` | same |
| Rust v1 corpus compiler (`corpus::generate_corpus`) | n/a | W0809, `corpus-v1` | same |
| `warrant-corpus-gen` (`analyse`, the CLI) | n/a | `GenError` code `level`, message = the W0809 sentence, lane `corpus-v2`; writes nothing | `warrant-corpus-gen/tests/hardware_refused.rs` |
| `realizes` model modules (`binding.rs`) | W0806 "model module is not algorithm profile" | unchanged; one fixture added | `bind-neg-model-module-is-hardware-profile.bindings` |
| TypeScript `warrant-compiler` and `test-bootstrap` | `UnsupportedProfile`, for **any** profile (`warrant-compiler/src/warrant.ts:499-512`) | unchanged | exists: `test-bootstrap/tests/warrant.test.ts:71` |
| Python `warrant-oracle` | parse failure, "the only profile is `algorithm`" (`parser.py:147-157`) | unchanged | exists: `tests/test_profile_header.py:37-42` |
| Go and the other corpus lanes | never read source; they read `corpus.json` | never see one | by the generator rows above |

**Every Rust crate that depends on `warrant-grammar`.**
`git grep -l 'warrant.grammar\|coding_adventures_warrant_grammar' origin/main
-- '*Cargo.toml'` lists ten files; removing the workspace manifest
(`code/packages/rust/Cargo.toml`) and `warrant-grammar`'s own leaves **eight
dependent crates**: `ca-assurance-report`, `game-clock`, `vos-manifest`,
`warrant-corpus-gen`, `warrant-ir`, `vos-capacity-probe`, `vos-link` and
`vos-model-sat`. Two of them read Warrant source and call the ordinary entry
points directly, and are not in the table above:

| Crate | Call sites (from reading) | After this work |
|---|---|---|
| `vos-model-sat` | `src/oracle.rs`: `parse_document` (~248), `check_warrant` (~371), `Evaluator::new` (~323); wildcard `_ => EvalValue::U8(bits as u8)` (~265) | the ordinary entries return W0809 for a hardware document, which the crate reports as its existing load error; no code change needed |
| `vos-link` | `src/contract_check.rs`: `parse_document` (~370), `check_warrant` (~377, ~385), `Evaluator::new` (~424) | same for the entry points; but `src/enums.rs` `warrant_type` matches `TypeExpr` exhaustively, so slice 2 added a `Bits` arm (implementation note: this was a code change) |

The other six either wrap the ordinary entries or never see a document the
user supplies; slice 2 confirms each (acceptance criteria). Downstream crates
are protected by the default refusal (9.1), not by exhaustiveness.

So **every non-Rust source reader already refuses the header**, because each
refuses any profile it does not know. No non-Rust file needs to change for the
gate to hold, and this document changes none. Their wording differs from 9.2;
aligning TypeScript's `UnsupportedProfile` text and the Python oracle's "the
only profile is `algorithm`" with the Rust W0809 sentence is a follow-up,
**#21391**, recorded here so it is not forgotten and deliberately not
done in this lane. Until it lands, the guarantee is "refused", not "refused with
one wording".

**Ordering rule.** The gate lands in the same PR as the parser change (slice 2):
from that PR on a hardware document parses, so no later PR may be the first to
refuse it.

## 10. Corpus and evidence exclusions

Three independent barriers keep `Bits` out of every non-Rust lane and out of the
polyglot corpus (VER04r):

1. `warrant-corpus-gen` refuses the document at `analyse` and writes nothing
   (9.3).
2. W0810 forbids `op` in a hardware document (4.3), and a corpus is built from
   ops, bindings and `corpus.profile`. There is nothing to emit.
3. **No IR level is added.** There is no `ir.bits` in VER04r section 4.1, so no
   lane could declare it and no suite could require it. This is deliberate. A
   later feature that wants `Bits` in a corpus must add that level through
   VER04r and every lane, with its own specification.

The VER04h evidence generator and the L0 harness generator refuse the document
by name (9.3) instead of failing construct by construct. The reason, recorded
because it will be asked: supporting `Bits` there would mean editing
`evidence_prelude.rs.txt` (about 5,225 lines, copied into every adopter) and
regenerating every adopter's evidence, for a profile that has no `op`s. This is
the lesson that "the checker accepts more than the generator emits" turned into
a rule: where the generator cannot emit a construct, it refuses the whole
profile by name.

Nothing in the hardware profile contributes to a `corpus.json`, a digest-equal
guarantee, or a `warrant-lane-evidence-v2` record.

## 11. Document location

Hardware documents live in **`code/specs/hardware/`** and in the fixture
directory **`code/specs/fixtures/warrant-profile-hardware-v1/`**, never at the
top level of `code/specs/`. The reason is concrete: two Rust tests read every
top-level `code/specs/*.warrant`, non-recursively
(`warrant-grammar/tests/wxd_checker.rs:590-596`, `tests/v0_compat.rs:173-181`),
and a changelog entry of the Python oracle describes a test that emits every
top-level document as well. A hardware document at the top level would be fed to
readers that must not see one.

Slice 2 adds a test that no top-level `code/specs/*.warrant` declares
`profile hardware`. Those readers, and that test, now also cover the contracts
`code/specs/contracts/<c>/<c>.warrant` (VER37 D18), so a hardware document
may not live there either. Fixtures follow `warrant-profile-algorithm-v1`: one file per
case with `-- expect:` on line 1. One shared fixture, `lane-refusal.warrant`,
is the document every lane test uses, so a later non-Rust change can pin the
same case.

Slice 4 added the directory `code/specs/hardware/` together with its first
document, `nibble-alu.warrant` (the nibble ALU of 3.1, byte for byte the fixture
`pos-nibble-alu.warrant` without its `-- expect:` line), where it can be run:
`tests/bits_eval.rs` runs its example and all 512 inputs of its models.

## 12. Resource limits

A width cap is an amplification factor: a width that sets an output size must be
bounded before any shift or allocation. Every limit below is tightened to a need
that is named, and is checked *before* the work it bounds.

| Limit | Default | Ceiling | Need |
|---|---|---|---|
| `MAX_BITS_WIDTH` | 16 | 16 | section 3.3 |
| `max_ands` (counted on `Aig::and_calls`, the work, not the node count) | `1 << 16` | `1 << 20` | the ceiling equals `ingot4-isa`'s `DEFAULT_MAX_ANDS` (`symbolic.rs:36`), so the Ingot-4 step fits |
| `max_input_bits`, `profile hardware` | 64 | 160 | Ingot-4 at `W = 12` is 120 state bits plus 17 input bits = 137; 160 is 137 rounded up to a multiple of 32. The nibble ALU is 9. Ingot-8's ISA state is about 173 bits (ING01's register table: 56 + 4 + 14 + 98 + 1), so the 160 ceiling will have to be raised when Ingot-8 comes: a one-constant change |
| `max_input_bits`, `profile machine` | 256 | 512 | VER04y 9: 138 for the Ingot-4 micro-architecture step (129 + 9 input bits), about 190 for an Ingot-8 step. The limit is **per profile**: `BlastLimits::validate` selects the ceiling from `file.profile`, never from the caller. The hardware row above is unchanged |
| `max_lower_nodes` (one unit per expression node visited, inlined bodies included, checked before each node) | 1,000,000 | 1,000,000 | equal to the evaluator's work budget (`CodegenLimits`, `codegen.rs:128`), so the circuit never accepts what the evaluator refuses; tightened to need: the largest legitimate model (Ingot-4's step) is orders of magnitude below it. Breach is W0813 |
| lowering depth (one counter for the whole lowering, call boundaries and inlined bodies included, 8.4) | 64 | 64 | equal to the evaluator's depth limit (`CodegenLimits`, `codegen.rs:128`), which is also counted across calls: the circuit never accepts what the evaluator refuses. Breach is W0813 |
| evaluator work | 1,000,000 | existing | `CodegenLimits`, unchanged |
| checker hardware-profile walk depth (`check_hardware_profile`, one level per expression or pattern node) | 256 | 256 | defence in depth. The parser builds left-associative chains in a loop, which its call-depth guard cannot see, so it bounds the *tree* depth of every expression it returns at `max_depth` (64, ceiling 128), whether the depth comes from an operator or postfix chain, from nesting, or from a wrapper such as `=>`, `if` or `match` over a deep chain: an over-deep tree is refused at parse time with `RecursionDepth`, the same `W0001` that nested parentheses get (VER04c, issue #21525). A parsed expression is therefore never deeper than 128 (plus at most 8 levels of `match` pattern in the walk); a hand-built AST has no parser behind it, so the walk caps itself at twice that ceiling. At about 3 KB a debug frame, 256 levels fit a 2 MB stack with room to spare; the earlier 4,096 did not (a debug build overflowed at roughly 680 levels on 2 MB). Breach is W0602 (`DepthBudgetExceeded`) |
| bit-blast fan-in of a model call | inlined, counted in `max_ands` and `max_lower_nodes` | | models are non-recursive; `max_ands` alone does not bound wiring-only work (8.4) |

W0811 is the width cap's own code, the way `MAX_FIXED_WIDTH = 4096`
(`evidence.rs:70`) has its own. W0813 is a budget breach. The pre-existing
`EXHAUSTIVE_BUDGET = 400_000` (`evidence.rs:64`) is not used by this profile.
Test the cap at 16, at 17, at 32 (the evaluator's `u32` word) and at 64 (the
host word width), in both debug and release builds.

Exhaustive-test thresholds (section 13) restated for the cap: a total of at most
16 input bits is exhaustive (`2^16 = 65,536` cases); above that, sampled.

## 13. The differential and hostile test plan

### 13.1 What is compared

For a model `f` and an input assignment `s`: `Evaluator::eval(f(s))` against
`Aig::simulate` of `blast_model(f)` (64 assignments per call, `aig.rs:250`),
read with `edge_value`. Three sources of models, all as **source text** through
the real parser and checker:

1. **Per-operator models**, generated for every row of 5.1 at each width.
2. **Hand-written composites** in `code/specs/hardware/`: the nibble ALU of 3.1,
   a 12-bit program-counter increment with a page-relative jump (`concat` plus
   `extract`), a rotate-through-carry, a sign-extended branch offset.
3. **Seeded random well-typed expressions**: 256 models from a fixed seed
   (depth at most 6, at most 3 parameters), printed to text; the seed is in
   every failure message.

| Regime | When | Cases |
|---|---|---|
| Exhaustive | total input bits `<= 16` | all `2^k`; the run asserts the count equals `2^k` exactly |
| Corners | always | the cross product of `{0, 1, 2^(N-1)-1, 2^(N-1), 2^N-2, 2^N-1}` per input, capped at 4,096 |
| Seeded random | total input bits `> 16` | 4,096 assignments from a fixed xorshift seed printed in the failure message |

Widths: exhaustive per-operator runs at `N = 1..=16` for one-operand forms (up
to `2^16` cases) and `N = 1..=8` for two-operand forms (16 bits in total);
sampled two-operand forms at `N` in `{9, 12, 15, 16}`. For shifts, the constant
counts are `{0, 1, N-1, N, N+1, 2N, 15, 16, 17, 32, 4294967296,
18446744073709551615}` at each width (counts that coincide at some `N` are
tested once), so the `n >= N` rows and the trap of 5.2 item 1 are always
exercised, including a count that a `u32` cast would turn into 0.
The static-argument forms are swept, not sampled: at each tested width `N`,
`extract` takes every `(hi, lo)` with `0 <= lo <= hi < N`; `concat` takes every
split `(A, B)` with `A, B >= 1` and `A + B <= 16` (120 splits); `zext` and
`sext` take every target `M` in `N..=16`. This mirrors
`bit-blaster/tests/exhaustive.rs` (exhaustive to width 8, random above).

A **third witness** for the per-operator rows: a plain Rust closure on `u128`,
written in the test from 5.1 alone and not from `bits.rs`. Two implementations
that share one misreading of the specification agree with each other; the
closure is what catches that.

### 13.2 Hand-written composites

| Composite | Why it is in the plan |
|---|---|
| nibble ALU (3.1) | all 512 inputs (4 + 4 + 1 bits); `zext`, `extract`, `bit` and `if` together |
| 12-bit PC increment with a page jump | `concat` plus `extract` at the widest Ingot-4 width. Inputs: `pc: Bits<12>`, `offset: Bits<8>`, `jump: Bool` = 12 + 8 + 1 = 21 input bits, so sampled |
| rotate through carry | the "rotate is `concat` and `extract`" claim of section 6, as a model |
| sign-extended branch offset | `sext` at `N` of 1 and of 8 to 12 |

### 13.3 Controls

1. **Circuit mutants.** A `Sabotaged<B: Backend>` wrapper, test-only **in this
   document's own tests**; VER04y 7.4 uses it, through the same lowering path, as
   an added control inside `discharge` (VER04y section 16, #21626). It
   implements **every** `Backend` method, primitive and provided, forwarding to
   the inner backend, and mutates exactly one method per instance; forwarding
   the provided methods explicitly is what keeps the wrapped backend's
   overrides in play. Because the derived operators are trait methods, a
   mutant can reach `zext`, `sext`, each shift, `extract`, `bit` and the
   comparisons. The mutants: `add` drops the carry into the top bit, `sub`
   becomes `add`, `ult` becomes `ule`, `mux` swaps its arms, `slice` is off by
   one, `concat` swaps its halves, `zext` becomes `sext`, each of `shl_const`,
   `shr_const`, `sar_const` is off by one, a constant has its low bit flipped,
   `and` becomes `or`, and a shift count wraps modulo `N` (the trap of 5.2 item
   1 in the form a backend can see: the count `N` becomes 0, so `shl(a, N)`
   returns `a`). **Each mutant must be killed by at least one model in the
   catalogue** (13.1 and 13.2). A mutant may be equivalent on any particular
   model, and that is not a failure. A mutant that no catalogue model kills
   fails the build. The lowering-side half of the same trap, an unclamped
   count that a `u32` cast turns into 0, is caught by the shift counts of 13.1.
2. **Source mutants.** Mutate the model text (`+` to `-`, `<` to `<=`,
   `extract<3,0>` to `extract<4,1>`) and compare the evaluator on the original
   with the circuit of the mutant. This shows the harness sees a fault on either
   side without adding a hook to production code.
3. **Different-circuit assertion.** Before a mutant counts as killed on a
   model, build it and the primary in one AIG and assert at least one output
   edge differs. A mutant that hash-conses into the primary on that model is
   reported as *equivalent on that model*, never as *killed*.
4. **Harness sabotage.** The differential binary is `harness = false` and takes
   `--sabotage always-pass`; BUILD runs it under
   `code/scripts/warrant_negctl.py`, the existing negative-control wrapper
   (`warrant-grammar/BUILD`), which requires the sabotaged run to be detected.
5. **Vacuity guards.** The case count equals `2^k`. The set of output bits
   that are expected to be constant is **derived from the `u128` reference
   closure** (13.1), by evaluating it over the same inputs: the `zext` high
   bits, `shl` and `shr` with `n >= N`, and `bit` with `i >= N` are constant
   in a correct model. Every other output bit must take both values. A bit
   that is constant in the circuit but not in the reference is a failure.
6. **Wiring control.** A `WiringOnly` backend takes the `bit-blaster`
   primitives but none of the overrides, so every derived operator runs its
   default body. The differential runs on it as well as on the overriding
   backend; this is what tests the defaults that the `BvDomain` adapter will
   use.

### 13.4 Hostile and fuzz tests

- **Types, each with its code:** `Bits<0>`, `Bits<17>`, `Bits<32>`,
  `Bits<64>`, `Bits<N>` and `Bits` alone are W0811; `Bits<>`, `Bits<-1>`,
  `Bits<18446744073709551616>`, `Bits<4`, `Bits<4,4>` and `Bits<Bits<4>>` are
  the existing parse error (`W0001`); `Bits<17>` in a document without
  `profile hardware` is W0808 (the gate runs first).
- **Static arguments:** `extract<3,5>` (W0301); `extract<16,0>` (W0811: the
  bound is outside `0..=15`); `extract<99999999999999999999,0>` (the existing
  parse error); `zext<3>` of 4 bits (W0301); `zext<17>` and `sext<17>`
  (W0811); `bits<16>(65536)`, `bits<4>(16)` and `bits<4>(x)` (W0301);
  `shl(a, n)` and `bit(a, i)` with a non-literal `n` or `i` (W0811).
- **Narrowing (4.2):** `Bits<4294967297>`, `zext<4294967312>`,
  `sext<4294967312>`, `to_bits<4294967297>` and `extract<4294967299,0>` each
  give W0811 (each would wrap to a valid value if narrowed with `as`);
  `bits<4>(4294967296)` and `bits<16>(4294967297)` each give W0301.
- **Width traps:** `concat` to 17 bits (for example `Bits<9>` with `Bits<8>`);
  mixed-width `+`, `==`, `if` arms; `shl(a, 4294967296)`;
  `shl(a, 18446744073709551615)`; `bit(a, 18446744073709551615)`; counts of 32
  at `N = 16`.
- **Resources:** nesting to the depth limit and one past it; an adder chain that
  crosses `max_ands`; input bits one past `max_input_bits`; and a
  **wiring-only fan-out chain** of 10 levels, where each model calls the one
  below it four times and contains no AND gate:

  ```text
  model m0(x: Bits<4>) -> Bits<4> = x
  model m1(x: Bits<4>) -> Bits<4> =
      extract<3,0>(concat(concat(m0(x), m0(x)), concat(m0(x), m0(x))))
  ...                                   -- through m10, each calling the level below
  ```

  Each level adds at most 5 to the lowering depth (`extract`, two `concat`s,
  the call, the body), so the whole chain stays under the depth limit of 64,
  while the visited nodes grow by a factor of at least 4 per level and pass
  `4^10 > 1,000,000`. Every level is pure wiring, so `max_ands` stays at 0. It
  must return **W0813 with the detail "lowering nodes"**, and the test asserts
  that detail, so the node budget and not the depth limit is what refused it.
  The time bound is a wall-clock backstop of 10 s (amended from about 2 s, see
  slice-5 note 12), and the run
  must still hold with memoization disabled in the test build. Slice 5 confirms
  the per-level node and depth counts against the real lowering and adjusts
  the level count if needed, keeping both properties (under depth 64, over the
  node budget).
- **Call depth:** a straight chain of 70 models, each calling the next exactly
  once (`m_k(x) = m_{k-1}(x)`), must return **W0813 with the detail "lowering
  depth"** and must not overflow the stack, in both debug and release builds.
- **Panics:** the panics of `bit-blaster` (`bv.rs:79`, `:373`) and every
  breach of a `Backend` precondition (8.2) must be unreachable from any source
  text, through **both** the `bit-blaster` backend and a `WiringOnly` backend
  (a test backend that implements only the primitives and takes every default
  body). The hostile file runs under
  `cargo test --release` as well, from this crate's own BUILD, because a width
  guard that is a `debug_assert!` disappears there.
- **Mutation fuzz:** byte-level mutation of the fixture documents (flip, insert,
  delete, duplicate a line), seeded, 10,000 iterations, run against the
  `bit-blaster` backend and against `WiringOnly`: the pipeline returns
  `Ok` or a coded error, never panics, and never returns `Ok` with a width above
  16.

## 14. Slice plan

Each slice is one PR. Sizes are source plus test lines, roughly. Every slice:
coverage at or above 95% for touched files, literate module headers with a truth
table or worked example, a `CHANGELOG.d` shard, and `/security-review` before
the push.

### Slice 1: this specification (no code)

`code/specs/VER04w-warrant-bits.md`; registry rows for W0808 to W0813 (and the
W0814 to W0819 reservation) in VER04i; a pointer from ING00 section 5 and from
VER04 section 10.

*Acceptance:* owner review. The table of 5.1 has a worked value for every row,
including `n >= N` for each shift and `N = 1` for `sar` and `sext`.

### Slice 2: grammar and parser, with the lane gate (about 350 + 500)

- `Profile::Hardware`; `TypeExpr::Bits`; W0808, W0810, W0811.
- `refuse_in_lane` and its call in every non-hardware Rust entry point, and the
  `warrant-corpus-gen` refusal. **The gate lands in the same PR as the parser
  change** (9.3, ordering rule).
- The checker answers a `Bits` type with **W0202** "not yet implemented in this
  version", the WX-D2 precedent (`checker.rs:60-68`; the module header names
  W0202 for it, and VER04i 2.6.1 lists W0202 as a reused code).
- Fixture corpus `code/specs/fixtures/warrant-profile-hardware-v1/`.
- No change to `code/grammars/warrant/`, to `warrant-syntax-v1/cases.json`, or
  to the hash pin in `tests/wxd_syntax.rs`.

*Acceptance:*
- every fixture gives its expected code and span;
- every lane row of 9.3 returns the exact W0809 text of 9.2;
- `tests/v0_compat.rs` hashes are unchanged;
- the syntax corpus and its case count are unchanged;
- no top-level `code/specs/*.warrant` declares the profile;
- `cargo build --workspace --all-targets` passes (eight crates depend on
  `warrant-grammar`: `ca-assurance-report`, `game-clock`, `vos-manifest`,
  `warrant-corpus-gen`, `warrant-ir`, `vos-capacity-probe`, `vos-link`,
  `vos-model-sat`);
- each of those eight crates' entry points refuses the fixture
  `lane-refusal.warrant` (a hardware document) with W0809, or is shown, by a
  test or by a read of its call graph recorded in the PR, never to see a
  hardware document; `vos-model-sat` and `vos-link` have a test each;
- the ordinary `parse_document`, `check_warrant` and `Evaluator::new` return
  W0809 for a hardware document, and only the `_hardware` entries accept it;
- no `match` over `TypeExpr`, `Type` or `EvalValue` in `warrant-grammar` has a
  wildcard arm (the audit of 9.1 layer 3 is recorded in the PR);
- fixture `reserved-name-model.warrant`: a hardware document with a model named
  `extract` (and others with a binding named `bits`, a variant constructor named
  `zext` and a record type named `sext`) gives W0810 on the name;
  the same text without the profile still checks.
- (added after review) `check_hardware` itself refuses, with W0810, an AST that
  was not produced by the guarded parser and holds an `op`, `ensures`, a float,
  or a reserved name (including a pattern binder and an error type or case);
  `type_mentions`, `tuple1_field_flip_last_eligible` and `inout_descriptor`
  fail closed for a hardware file; an `Evaluator` for a hardware document
  yields no `ExampleCase` (`extract_example_case`, lane `rust-l0`), because
  nothing in the profile contributes evidence (section 10).

### Slice 3: checker (about 600 + 700)

`src/bits.rs` (`BitsTy`, `MAX_BITS_WIDTH`, the functions of section 7);
`Type::Bits(u32)`; every rule of 3.5, 4.2 and section 6.

*Acceptance:* a positive and a negative fixture per row of 3.5; every refusal of
section 6 by name, with its message; `bits.rs` against a `u128` reference,
exhaustively at `N = 1..=6`; the cap tested at 16, 17, 32 and 64 in debug and
release; a pure v1 document that names a model `extract` still checks.

*Wildcard sites (acceptance, added after the slice-2 review).* Slice 2 removed
the direct-scrutinee wildcards over `TypeExpr`, `Type` and `EvalValue`, but
tuple-scrutinee matches, `if let` and `matches!` still default for a new
variant, so they sit **on** the hardware lane once `Type::Bits` exists (the lane
gate protects only the entries that refuse, not `check_hardware`).  Slice 3
gives each of these sites in `checker.rs` an explicit `Bits` arm, or records in
a comment why the wildcard is right for `Bits`: around lines 518, 543, 2471,
2497, 2511, 2585, 2666-2682, 2807, 2814, 2847, 2873, 2877 (which defaults to
`Type::Bool`), 3062 (`concat`: section 3.5 wants a `Bits` arm), 3481, 3638, 3674
and 4285 (line numbers at the slice-2 head).

*Implemented (slice 3).* The wildcard audit is recorded in
`code/packages/rust/warrant-grammar/CHANGELOG.d/00175-ver04w-slice3-bits-checker.md`.
Three things the implementation fixed that the text above left open:
`to_nat` is overloaded on `Bits` but `to_int` is not (a `Bits` value has no sign,
so `to_int(a)` is W0301 like any non-fixed operand); `bits<N>(k)` with a `k` that
is not a bare integer literal (`-1`, `5u8`, a name) is W0301, and the literal
`bits<N>(k)` accepts both decimal and lowercase hexadecimal `k`; a `model` body
must start on the line of its `=` (the layout rule of the existing parser), so
the example of 3.1 is written with `add_c`'s body on one line.

Replacing the W0202 `TypeExpr::Bits` arm in the checker must keep a backstop
against a hardware AST relabelled to `Profile::Pure` (the `profile` field is
public): an ordinary-entry `check_warrant` must still not accept a `Bits` type.

### Slice 4: evaluator (about 350 + 500)

`EvalValue::Bits`; evaluation of every form; `example`s in hardware documents
run; the nibble ALU document lands in `code/specs/hardware/`.

*Acceptance:* every worked value of 5.1 as an `example` in a fixture document;
exhaustive agreement with the `u128` reference at `N = 1..=4` for every
operator through the real parser; work and depth budgets return W0703;
`size_of::<EvalValue>()` still within `READ_COPY_NODE_BYTES` (the const assert
at `codegen.rs:300`). The issue's "can be executed" is met here.

*Wildcard sites (acceptance, added after the slice-2 review).* Slice 4 gives
each of these sites in `codegen.rs` an explicit `EvalValue::Bits` arm, or
records why the wildcard is right: around lines 1355, 1535, 1787-1848 (the fast
paths), 1988-2208, 2249 and 2275 (`values_equal`, where `_ => l == r` would
compare `Bits` of different widths structurally), 2313 and 2349 (line numbers at
the slice-2 head).

*Implemented (slice 4).* `EvalValue::Bits { width, value }` and the evaluation
of every form of 3.5 (`Evaluator::eval_bits_call`, with the arithmetic in
`src/bits.rs`, so the checker and the evaluator share one definition); the
public entry `codegen::run_hardware_examples`, which is what "an example runs"
means for a hardware document (a fresh work budget per example, each body must
be a `Bool`). The tests are `tests/bits_eval.rs` and the fixture
`pos-worked-values.warrant` (every worked value of 5.1 as an `example`, 47 of
them). The `u128` sweep is exhaustive at `N = 1..=4` (every operand pair or
value, shift counts `{0, 1, N-1, N, N+1, 2N, 15, 16, 17, 32, 2^32, 2^64-1}`,
every `extract` pair, every `zext`/`sext` target, `concat` with a 1 to 4 bit low
half, `to_bits` from `Int`, `Nat`, `U8`, `I8`) and runs through the real parser
and the hardware checker; nine mutant references (a masked shift count, a
logical `sar`, a swapped `concat`, an unwrapped add, ...) must each be caught.
Four things the implementation decided that the text above left open:

- The overloaded names (`shl`, `shr`, `sar`, `bit`, `bit_and`, `bit_or`,
  `bit_xor`, `bit_not`, `to_nat`, `concat`) are the `Bits` forms exactly when
  their first operand is a `Bits` value; `bits`, `to_bits`, `extract`, `zext`
  and `sext` are claimed only when the document is `profile hardware` (the
  reservation of 3.6).
- A `Bits` node charges one work unit, like every other node. The extra
  `ceil(w/8) - 1` that the fixed-width shifts charge is not charged here: the
  width is at most 16, and the circuit side of the argument (8.4) counts nodes,
  so the two budgets stay comparable.
- `EvalValue::Bits` has no integer view: `as_u64`, `as_i128`, `as_fixed` and
  `as_bool` answer `None`, so no integer operator can accept one by accident;
  `to_nat` is the only way out. Its TFV spelling (`encode_tfv`,
  `encode_portable`) is `I<value>` and exists only so that the encoders stay
  total: no corpus or evidence record contains a `Bits` value (section 10).
- A shape error in a hand-built tree (mixed widths, a non-canonical value, a
  literal out of range, wrong arity, a static argument on an overloaded name such
  as `shl<8>(a, 1)`) is W0702, never a panic. This is promised for every operator
  that *computes* on `Bits`, `==` and `!=` included (both operands `Bits`, one
  valid width, canonical values); a non-canonical value that is only passed
  through (`model f(a) = a`) is not inspected, because the entry that builds the
  environment decides the shape of the inputs it supplies.
- The evaluator accepts any non-negative integer as a shift count or bit index
  (a `Nat` parameter or a `U8` works); that the count is a literal is the
  checker's rule (W0811), not the evaluator's. A count too large for a `u64`
  saturates to `u64::MAX` (every count of `N` or more has one answer, 4.2: no
  narrowing before the range check), and a `bits<N>(k)` whose `k` does not fit a
  `u64` is out of range (W0702), never reduced modulo `2^64`.

*Wildcard sites (slice 4).* The audit is recorded in
`code/packages/rust/warrant-grammar/CHANGELOG.d/00177-ver04w-slice4-bits-evaluator.md`:
every `EvalValue` match that listed variants got an explicit `Bits` arm, and each
remaining `_ =>` carries a comment saying why it is right for `Bits`
(`values_equal` has an explicit `Bits`/`Bits` arm that compares the width as well
as the value).

### Slice 5: bit-blast and differential (about 700 + 900, new crate)

`warrant-bitblast` with `Backend` (primitives plus provided methods), the
`bit-blaster` implementation that overrides them, `lower`, `blast_model`, W0812, W0813 and all of section 13. Package files: BUILD,
BUILD_windows, README, CHANGELOG (or `CHANGELOG.d/_meta.md`),
`required_capabilities.json` (pure).

*Acceptance:* all of 13.1 to 13.4; every mutant killed; the nibble ALU agrees on
all 512 inputs. The issue's done condition is met here: a Warrant model over
`Bits` is executed and bit-blasted, and the two agree, **`exhaustive`** at small
widths and **`sampled`** above.

*Implemented (2026-12-15).* Divergences from the sketch above, each deliberate:

1. `lower` takes `file: &WarrantFile` and a `LowerLimits` besides `checked`, because
   `CheckedWarrantModule` does not carry the model bodies.
2. `Backend` has one more provided method, `check_budget(&self) -> Result<(), BlastError>`
   (default `Ok`); `AigBackend` overrides it to enforce `max_ands` on `Aig::and_calls`
   after each operator, so an overshoot is bounded by one operator.
3. Provided methods return `Result`; a limit above its ceiling is W0813 with detail
   "limit above its ceiling" (refused, never clamped); a breached precondition of a
   provided method is W0812 `Precondition`.
4. W0812 and W0813 are `BlastCode` in `warrant-bitblast/src/error.rs`, not variants of a
   `warrant-grammar` enum (those are per phase). The model has one scalar output port,
   named `result`; `Blasted::evaluate` and `AigBackend::with_aig` were added for tests.
5. `*`, `to_nat`, `match`, tuples, lists, quantifiers and projections are W0812; an
   ill-typed tree handed to the lowering is W0812 `IllTyped`, never a panic.
6. The lowering depth counter IS reachable at the default limit: a 65-model call chain
   (`m0` to `m64`) passes the default parser and checker and is refused by the lowering
   with W0813 "lowering depth". Direct and mutual recursion handed to `lower` (through a
   well-typed twin, since the checker refuses recursion) are stopped by that counter alone.
   A 70-model chain needs a raised checker limit (the default is W0602 at depth 64), and
   a nesting of 64 in one expression cannot be written (the parser spends about two of its
   levels per nesting), so those two tests use `with_checked_limits` or a smaller explicit
   `max_depth`.
7. Mutants of derived operators are applied twice: `Sabotaged` forwards every method;
   `SabotagedPrimitives` forwards only the primitives, so the trait's default bodies
   run over the mutated primitive. A mutant counts as killed if either kills it.
8. Hardware composites added to `code/specs/hardware/`: `pc-increment`,
   `rotate-through-carry`, `branch-offset` (with `nibble-alu`, the four of 13.2).
9. The differential is a TF01 `harness = false` test; it takes about 54 s in debug and
   7 s in release, so BUILD also runs it in `--release`; the coverage run passes
   `--timeout 900` because the debug differential is silent for longer than tarpaulin's
   60 s default.
10. `to_bits<N>(x)` accepts an UNSUFFIXED integer literal, optionally negated and
    parenthesised, and nothing else ("literal x only", 5.1). A suffixed literal (`200u8`,
    `-128i8`, `-(-128i8)`, an `i16` or `i64` minimum) is W0812: the evaluator wraps a
    fixed-width negation (`-(-128i8)` is `-128i8`, so `to_bits<16>` gives 65408), while the
    lowering negated in `i128` (128). The review found that mismatch; the typed forms are
    refused rather than reimplemented, and `tests/lowering.rs` pins each.
11. The mutant sweep (13.3) is a subset: widths 1 to 5 of the one- and two-operand
    families and literals, concats whose id is shorter than 14 characters, the Bool
    operators, the composites and 24 random models. Every one of the 13 mutants is killed
    inside it; the full catalogue is not re-run per mutant.
12. The fan-out chain of 13.4 (ten levels, four calls per level) must be refused by the
    node budget in under 10 s (it takes well under 0.5 s on an idle debug build); the test
    asserts 10 s. *Amended:* the first form asserted 2 s, and a loaded `windows-2025` CI
    runner measured 2.04 s. The `lowering nodes` detail, not the clock, is what shows the
    node budget refused the chain; the clock only catches a runaway walk, so it now uses
    the same 10 s ceiling as the call-depth test.
13. Two guards in `diff.rs` (the "lowering refused" and the circuit-constant-bits checks
    on the second backend) are implied by the mismatch check against the evaluator and
    cannot fire alone; they stay as readable diagnostics, not as independent oracles.
    The negative control `default-body-mutant-is-seen-by-the-primitives-wrapper-only`
    shows the two backend shapes differ: a `slice` mutant is seen through the trait
    defaults and not through the overriding backend.
14. `lower` builds a name table of the models once, and caches each signature, so an
    inlined call is a hash lookup (it was a linear scan of the document, twice per call).
15. `warrant-bitblast` never depends on `hw-proof`; the BUILD file pins it with
    `cargo tree` (BUILD only: the Windows file has no portable negation).

### Slice 6: aggregates (about 300 + 400)

**Moved to [VER04y](VER04y-warrant-machine-refines.md) section 3** (#20811, its
slice 5 there). The sketch below is the original plan and is superseded by that
text; in particular the port names are `<param>.<path>` with dot-joined canonical
leaf paths, not the underscore form shown.

Tuples and records of `Bool` and `Bits` as model parameters and results:
projection, construction, flattening into named ports (`state.pc`,
`state.lo.cy`; leaf paths are dot-joined, VER04y 3.6). This is the bridge to #20811 and is **the first slice of #20811**
(decided at the slice 5 review: #20810's done condition is met by slice 5, a record is
needed only by `machine` and `refines` state types, and the change is additive because
`lower` takes arguments as values and ports are named).

*Acceptance:* a record-in, record-out step model agrees exhaustively; port names
and order are pinned by a golden file; a record with a non-blastable field is
W0812 naming the field.

## 15. Forward compatibility with `machine` and `refines` (#20811)

What #20811 (`machine`, `refines`), the Ingot-4 machine and #20812 (the HNL
binding) need, and what this design already gives them.

| Later need | Provided by |
|---|---|
| **A state type**: a record of `Bits` fields | VER04y 3 (formerly slice 6). Records allow 32 fields (`MAX_FIELDS`, `parser.rs:346`); Ingot-4 has 24 (`pc acc cy regs[16] stack[3] sp halted`). Flattening is by declaration order into one leaf per field with a canonical dot-joined path (VER04y 3.6); the `hw_proof::Machine::fields() -> Vec<FieldDef>` identifier (`refine.rs:164-194`) is formed by the slice-6b adapter as `f<index>_<path, dots replaced by underscores>` |
| **Next-state functions** | A `machine` step is a pure model `step(s: State, e: Ext) -> State`. `init`, `done`, `ext` and `obs` of `hw_proof::Machine` are pure models returning `Bool` or `Bits`. No new expression form is needed; `machine` is a declaration that names existing models |
| **Running the same model in `hw-proof`** | `Backend`'s required methods are `BvDomain`'s twelve operations plus `width`, and every other method is provided, so VER04y 7.1 and 7.2 add `impl<D: BvDomain> Backend for DomainBackend<D>` (primitives only; the defaults do the rest) in the `warrant-machine` crate, which depends on `hw-proof`. `lower` takes its input values as arguments, as `Machine::step` receives `a: &[D::V]`. A Warrant machine then runs in `Concrete` and `Symbolic` unchanged, and `warrant-bitblast` never depends on `hw-proof` |
| **Comparison with the Rust `BvDomain` ISA** | Both become AIGs over the same named inputs; #20812 builds one miter. The operator set is closed under `BvDomain`'s primitives, so nothing in a Warrant machine is inexpressible on the other side |
| **`refines(impl, spec, abs, inv, steps)`** | `abs` in `hw-proof` is wiring only (`AbsMap`, `refine.rs:368`: "no inversion, no arithmetic"), which `extract` and `concat` express. `inv` is a `Bool` model. `steps` is a literal bound, like `Refinement::new(machine, source, k)` |
| **HNL binding by SHA-256** | W0810 leaves `assume` available in the profile, so a claim can name a netlist digest in a declaration without a new header form |
| **Diagnostics** | W0814 to W0821 are assigned to VER04y 8 (4.4) |

### 15.1 Things #20811 must decide

Flagged now so nothing here blocks them:

- **Register files.** A 16-register file is 16 record fields plus a 16-arm `if`
  ladder to read `regs[r]`. That works within every limit here but is verbose. A
  fixed-size array type or a `select` built-in is **deferred** (VER04y decision
  16): models are written one per next-state field, so the lowering depth stays
  under 64. Both would lower to `mux` and need no new backend primitive.
- **Widths above 16.** Packing a register file into one value would need far more
  than 16 bits. This design does not need it (records are the state), and the cap
  can be raised without changing any accepted document (3.3).
- **Sequential depth.** `Blasted` is one combinational evaluation. Unrolling
  `steps` copies is `hw-proof`'s job, as it is today for netlists; VER04y 7.2
  generalises that driver over a transition system, and 9 bounds `steps` at 8.

### 15.2 The 12-bit ceiling and the 16-bit cap

The widest Ingot-4 field is 12 bits and the cap is 16, so a `machine` may carry
a field or two of headroom, and `concat` of a 12-bit address with a 4-bit page
nibble is exactly 16 and is accepted.

### 15.3 Note for #20811: the Ingot-4 machine is written at `W = 12` only

`ingot4-isa` takes `W` as a run-time value in `8..=12` (`src/lib.rs:63-66`). A
Warrant machine has literal widths, so it is one document per `W`. **The Ingot-4
Warrant machine is written at `W = 12` only**, the architectural width, with
`model Pc = Bits<12>` as the single point of change. A narrower `W` is not a
second machine; if one is ever needed it is another document. A width-generic
machine would need const generics on models, which section 3.2 declines. This is
a decision recorded for #20811, not a limitation of `Bits<N>`.

## 16. Open questions and deferred work

### 16.1 Deferred (future work, not open)

- **`x[hi:lo]` bracket sugar.** `extract<hi,lo>(x)` follows the "named functions,
  no new operator tokens" rule of VER04j 3.2. The bracket form is a parser-only
  desugaring that could be added later.
- **`0b` binary literals.** `0b1010` needs a new token and so a re-pin of the
  `.tokens` hash and the syntax corpus in both TypeScript lanes. Until then
  `bits<4>(10)` and `bits<4>(0xa)` are the spellings.
- **Operators of section 6.** Each has a reserved QF_BV row (5.3).
- **Widths above 16** (3.3): one constant, when a chip needs it.

### 16.2 Open

The follow-up for non-Rust wording is **#21391** (TypeScript's
`UnsupportedProfile` and the Python oracle's "the only profile is `algorithm`"
do not say "unsupported in this lane"). It is tracked as an issue, not open in
this document; it is decided in 1.1 item 3 and 9.3.

1. **`to_bits` from `F32`/`F64`.** Excluded here because W0810 refuses the float
   types in a hardware document; revisit only if a chip model needs a float
   constant, which none planned does.
2. ~~Whether slice 6 belongs to #20810 or #20811.~~ Closed at the slice 5 review: it is
   the first slice of #20811 (14, slice 6), and its text is VER04y section 3.

### 16.3 Risks

- **A shared misreading.** If 5.1 is wrong, the evaluator and the circuit can
  agree on the wrong answer. Mitigation: the third witness of 13.1, and in
  #20812 the independent `BvDomain` model.
- **New enum variants break downstream matches.** Eight crates depend on
  `warrant-grammar` (14, slice 2). Slice 2 builds the whole workspace.

## 17. Status words

This document uses the labels of VER04h and VER18 and uses them narrowly.

- **`exhaustive`** is the label for evaluator and circuit agreement over the
  *full* input domain of a model (total input bits at most 16).
- **`sampled`** is the label for a seeded or corner-case run above that.
- **`checked`** is the word for a claim discharged by a checker that replays a
  certificate (VER18 section 2.1 (`VER18-hardware-proofs.md`)), for example a `refines` claim discharged by
  `sat-drat` in #20811. It is the strongest word any part of this profile can
  claim.
- **`proved`** is **never used** by this document or by anything built from it.
  It is reserved, in VER18, for the `kernel` method, which does not exist yet.

Nothing in #20810 is `checked` or `proved`. The differential of section 13 shows
that the evaluator and the circuit agree on the inputs tried; it does not show
that either matches the QF_BV meaning on inputs not tried (the third witness
and the exhaustive regime narrow that gap, and the mutants show the harness can
see a fault; they do not close it). #20811 should carry the label per *method*,
not per claim kind.

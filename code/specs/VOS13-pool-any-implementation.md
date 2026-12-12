# VOS13 — The evidence-only pool-any implementation

**Status:** Draft. `vos-pool-any` implements the `any` and `safety` tiers of
[VOS11](VOS11-pool-contract.md) at its fixed X1 shape `B = 8`. It is evidence
only and is not a shipped allocator. It makes no claim about another width,
compiled-code proof, or X3 evidence.

**Builds on:** [VOS01](VOS01-component-contract-model.md) section 3,
[VOS02](VOS02-interface-contracts-and-profile-linking.md) sections 3.1–3.3,
VOS11, and VOS04 sections 5.2 and 5.6.

---

## 0. Scope and sequencing

VOS-C01a adds only `vos-pool-any`, the `-any` realization of the shared
`vos-pool-contract`. It follows the canonical bitmap implementation VOS-C01i.
The safety contract and fixed shape are owned by VOS11. This implementation
exercises every safety-permitted allocation choice using a private oracle
register. It is for model and evidence use; it must not be advertised as an
allocator for an OS image.

The local work order is C01c, C01i, C01a, then reusable declaration-context
validation VOS-D158. C01a proceeds locally after C01i while the parent PRs wait
for CI; D158 remains after C01a so it cannot block exercising the full any
obligations.

## 1. Crate kind and interface

`vos-pool-any` is a class K Rust crate with `kind = "any"`, contract
`vos-pool-contract`, and obligations `any` and `safety`. It carries neither
`policy` nor `canonical` or `representation`. Its normal Rust dependency is
only `vos-pool-contract`; the `ghost` feature is for evidence and is not in the
ordinary surface. Its public marker implements the existing `Pool` trait with
`B = 8`.

The `any` kind is checked by the generated document and tooling (VOS02 R6 and
VOS04 section 5.6). `vos-pool-any` is not a product allocator, is not included
in an image, and makes no availability or liveness claim.

## 2. State and oracle

The implementation state has exactly two numeric fields, in this order:

```text
Impl(mask: U8, lastchoice: U8)
```

`mask` is the free-id bitmap: bit `i` is one exactly when id `i` is free.
`lastchoice` is the raw, full-byte oracle register and is the last numeric
field, as required by VOS02 CC11. It is private in ordinary Rust code. The
state image used by the evidence-only ghost wrappers has the same fields in
the same order and forwards both bytes unchanged. No wrapper masks, clamps,
normalizes, or regenerates `lastchoice`.

`init()` returns `(0xff, 0)`. `build(M)` packs the eight membership Booleans
into `mask` and sets `lastchoice` to zero. `alpha_w` converts `mask` to the
abstract pool and drops `lastchoice`. `alpha_build_with_oracle` separately
checks abstraction for all 256 masks and all 256 raw oracle bytes.

The evidence harness may set an oracle value before each component entry, as
described by VOS01 section 3.2. The obligations establish per-entry behavior
for every raw byte. They do not claim that a trace with one fixed oracle value
contains every nondeterministic trace.

## 3. Operations

### 3.1 Allocation

For `mask == 0`, `alloc` returns `Empty`, leaves `mask` at zero, and preserves
`lastchoice`. For a nonzero mask:

1. If `lastchoice < 8` and that id's bit is set, return that id.
2. Otherwise return the lowest-numbered set bit.
3. Clear only the returned id's bit and preserve the raw `lastchoice` byte.

Thus every returned `Id` was free, `Empty` occurs exactly for an empty free
set, and each free id is witnessed by an oracle byte equal to its id. An
unavailable or out-of-range oracle falls back to the lowest free id; it never
causes `Empty` for a nonempty mask. No sentinel encoding is used.

### 3.2 Free

`free(id)` follows VOS11 for every `u8`: a valid allocated id yields `Freed`
and sets only its bit; an already-free id yields `Unchanged` and leaves the
state unchanged; `id >= 8` yields `OutOfRange` and leaves the state unchanged.
Every path preserves the original `lastchoice` byte. In particular, the
obligations cover invalid id 255 and oracle value 255.

## 4. Full-byte obligations

The committed `obligations-any.part` has two full-byte allocation/abstraction
claims and 64 free-operation claims. `alloc_any_choice` binds all 256 masks and
all 256 oracle values. `alpha_build_with_oracle` binds all 256 abstract masks
and all 256 oracle values. The free claims split the oracle domain into
64 consecutive four-byte chunks using two Boolean binders; each also binds
all 256 masks and all 256 id bytes. Each claim has 262,144 binder assignments,
and the 64 claims cover 16,777,216 distinct `(mask, id, choice)` triples.
This is a planned product until the generated evidence runs and reports its
measured counts. Do not sample, narrow to fewer oracle bits, or reduce the
claim set. The claims remain within VOS04's 400,000-case per-claim X1 budget.

The image-oracle equality is the first conjunct of `alloc_any_choice` and of
every free claim. Generated external controls use `field-flip-last` on both
`alloc_img` and `free_img`, and the selected claim must actually fail. Output
faults target claims that call the affected export. Internal Warrant controls
and external sabotage controls are counted separately.

## 5. Independent and generated evidence

Host behavior tests use an independent Boolean-array model. They cover all
mask/oracle allocation pairs, every mask/id free pair including all invalid
bytes, oracle preservation, and allocation/free interactions with the oracle.
The host model does not call the implementation's helpers to derive expected
results. The generated Warrant evidence checks the claims over their admitted
domains and runs property, fuzz, and per-claim sabotage controls.

The crate records its coverage floor and declares required capabilities.
`BUILD` and `BUILD_windows` are generated from `vos.toml`, the evidence
bindings, sabotage plan, and generated document. Component checks cover the
document, build rows, shape, and capabilities. A pass is evidence for the
declared Warrant obligations and Rust checks only; it is not a compiled-code
proof or a second-width result.

## 6. Boundaries

The oracle remains a private register and is dropped by abstraction. Future
stale-handle detection, ownership, freelist representations, resource
zeroing, resource contents, and OS-specific allocation policy are outside
this component. Model-SAT and X3 evidence are also outside C01a.

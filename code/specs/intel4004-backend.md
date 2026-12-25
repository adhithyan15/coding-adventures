# `intel4004-backend` — Intel 4004 backend for jit-core / aot-core

**Status:** Proposed v0.3.0 — Phase 4 of the historical-arch backend migration; the first Route-B Nib arithmetic slice adds `add_u4`.
**Migration plan:** [`HISTORICAL-ARCH-BACKEND-MIGRATION.md`](HISTORICAL-ARCH-BACKEND-MIGRATION.md).
**Predecessor (deprecated):** `iir-to-intel4004` v0.4.0.

Mirror of [`ge225-backend`](ge225-backend.md) — same shape, same
`Backend` trait, just for a different historical arch (the 1971
Intel 4004, the world's first commercial microprocessor).

## Public surface (v0.1.0)

```rust
pub struct Intel4004Backend;

impl jit_core::backend::Backend for Intel4004Backend {
    fn name(&self) -> &str { "intel4004" }
    fn compile(&self, ir: &[CIRInstr]) -> Option<Vec<u8>>;
    fn compile_function(&self, ctx: &FunctionContext<'_>, ir: &[CIRInstr]) -> Option<Vec<u8>>;
    fn run(&self, _: &[u8], _: &[Value]) -> Value;
        // panics — emit-only target
}

pub fn compile(ctx, cir) -> Result<Vec<u8>, BackendError>;
pub enum BackendError { /* 5 variants */ }
```

## CIR ops covered

| Family | CIR mnemonics | Status |
|--------|---------------|--------|
| Constants | `const_*` (every int type + bool) | ✓ |
| Move | `mov_*` | ✓ |
| Unsigned nibble addition | `add_u4` | ✓ — accumulator addition, modulo 16 |
| Returns | `ret_*`, `ret_void` | ✓ |
| Port I/O (NIB00 N18) | `io_out port, value`, `io_in port` | ✓ — `SRC` plus `WRR` / `WMP` / `RDR` |
| Anything else, including other arithmetic, comparisons, and labels | — | returns `None` |

Same op set as `iir-to-intel4004` v0.3.0.  All trivial-ROM byte
sequences from the lang-aot intel4004 e2e smoke test
(`[0xD5, 0x40, 0x00]` for `const_i64 v=5; ret_i64 v`) reproduce
byte-for-byte through the new pipeline.

## Port I/O (NIB00 N18, #22963)

Port numbers 0 to 15 are ROM ports, 16 to 19 RAM output ports 0 to 3; the
sequences are in NIB00 N18. A function that uses ports halts with a `JUN` to its
own address instead of `JUN 0x000`, which would restart it and repeat every
write, so it must be the entry at ROM address 0, and the caller of
`compile_with_global_slots` passes the address the code will sit at (`compile`
assumes 0; the `Backend` trait methods decline port functions). It also reuses the registers of
dead values (the code is straight-line) and spills a live accumulator value
before clobbering it. Other functions are lowered exactly as before.

## Why is `Backend::run` not implemented?

Per the migration spec, the historical-arch backends are
**emit-only**.  Bytes go to a downstream simulator
(`intel4004-simulator`), the in-tree `intel-4004-assembler` for
round-trip disassembly, or an EPROM burner for a 4004 dev board.
`Backend::run` panics with a clear message.

## Tests (17 unit tests)

- 3 Backend trait basics (`name()`, `compile` returns `Some`/`None`,
  `run` panics).
- 1 empty-CIR HALT_LOOP fallback.
- 5 trivial-ROM regressions: const 0/5/15/-1/bool=true → exact bytes.
- 1 out-of-range immediate → `ImmediateOutOfRange`.
- 1 two-const eviction trace (5 bytes).
- 1 ret-of-evicted-var-emits-LD trace (6 bytes).
- 1 ret_void-only → exact 2-byte HALT_LOOP.
- 1 undefined-var-in-ret → `UndefinedVariable`.
- 1 `mov_i64` byte trace (7 bytes).
- 1 unsupported-op (`add_i64`) → `UnsupportedOp`.

All pass on first try.

## `add_u4` semantics and boundary

`add_u4 dest, lhs, rhs` accepts two virtual-register operands whose values
are nibbles. The 4004 `ADD Rn` instruction computes the accumulator sum modulo
16; its hardware carry flag may reflect overflow, but Nib's `u4` result is
only the low four bits. The backend keeps that result in its accumulator-owned
virtual register until a later instruction needs to evict it, using the same
register/accumulator ownership rules as constants and moves.

This operation does not authorize wider values to use nibble arithmetic:
`add_u8` and other typed additions remain unsupported. Constants outside the
4004 immediate range remain typed `ImmediateOutOfRange` failures. This slice
does not add comparisons, branches/labels, saturating addition, or general
function-call support. Oct's `u8` modulo-256 and saturating semantics are
unaffected.

The Route-B regression compiles a Nib source program through Nib IIR and AOT
specialization, emits 4004 bytes, and runs those bytes on the in-tree 4004
simulator. For `15 +% 1`, the independent language oracle is `(15 + 1) mod
16 = 0`; the observed accumulator at the generated `JUN 0x000` return loop
must equal that value. A constant-return control checks the same path. An
out-of-range literal remains a refusal. Existing Route-A golden images are
not evidence for this Route-B behavior.

## Non-goals (v0.3.0)

- No `run` execution (the panic is the contract).
- No cross-function `call` support.
- No `jit-core` registry registration — JIT is best-effort per
  GUIDING CONSTRAINT.
- No arithmetic, comparison, or branch ops — out of scope for the
  current op-set parity.  Future increments can add them as
  needed.

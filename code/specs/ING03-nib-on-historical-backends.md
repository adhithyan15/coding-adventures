# ING03 - Nib on the other historical backends

**Status:** Proposed. Spec only. Written 2026-12-14 against `origin/main` at
`a89a2c28fed`; split out of ING02 (sections 9 and 10.2 of the first draft) so it can
be reviewed separately. Priority order set by the owner on 2026-12-14.
**Companion:** `ING02-nib-iir-ingot4.md` (Nib on Ingot-4 and the 4004; the
narrow-width frontend mode, `ingot-legalize` and the module-emitter design that
several of these backends will reuse).
**Related:** `LANG106-retire-compiler-ir-route.md`, `HISTORICAL-ARCH-BACKEND-MIGRATION.md`,
`ING01-ingot-scaling-roadmap.md` section 6.

---

## 1. Scope, matrix and priorities

### 1.1 What "Nib works on all backends" should mean

Not "every backend compiles `fn main() -> u8 { return 42; }`" (that is the
`historical_round_trip.rs` test for Twig `7`, and compares **bytes**, not
behaviour). It should mean, for each backend `T` that has a simulator in this
repository:

> For every row of the **Nib subset matrix** that `T` claims, the emitted image,
> executed on `T`'s simulator, produces the same observable result as the IIR
> interpreter (`vm-core`) running the same Nib source; and for every row `T` does
> not claim, the compiler refuses with a named reason that is a *capacity or
> architecture* limit, never a missing implementation.

A backend without a simulator in the repository gets an **emit-only** row: it
may claim compile-and-disassemble, labelled "not executed", and never counts as
"Nib works".

The matrix grammar copies two existing ones: `lang_matrix.rs` (a `Prog` lists
the backends proven to run it; present-but-wrong fails loudly, an absent tool
skips) and the CI-S15 expected-failure row (a documented gap that fails loudly
when it closes, LANG106 Phase 2).

### 1.2 The rows (the Nib subset ladder)

| Level | Rows (each is a Nib program with a source-level expectation) |
|---|---|
| **N0** | `main` returns a literal; `let` and return of a literal |
| **N1** | straight-line `u4` and `u8` arithmetic: `+%`, `-`, `+?`; `bool` literals |
| **N2** | the six comparisons, `if`/`else`, `for`, `while`, `&&`, `\|\|`, `!` |
| **N3** | calls: zero, one, two arguments; value returned; **a caller local live across a call** (the clobber defect of ING02 section 1.4); a two-edge chain |
| **N4** | `&`, `\|`, `^`, `~` |
| **N5** | statics (whatever the backend's policy is: registers, RAM, or a refusal row) |
| **N6** | `*`, `/`, `%`, shifts (helpers on machines without them) |

`u8` is native on every 8-bit-or-wider target and a register pair on the 4004;
the rows are the same, the lowering differs. The golden programs G1-G7 are rows
in N1-N3 for the 4-bit targets; B1-B9 (ING02 section 7.5) are the same ladder.

Observation: each target adapter says how a run ends (the repository's existing
halt conventions below) and where the result lives. The harness reads the
simulator's registers after the halt and compares with the interpreter's
`main` return value; for `u8` results wider than the target's exit channel, the
register is read directly (the lesson in `lessons.d/lang-full-n6-...`: an
exit-code channel truncates to 8 bits and cannot prove a wrap).

Proposed home: `code/packages/rust/lang-aot/tests/nib_subset_matrix.rs`, one
`Cell { target, row, state }` per pair, with `state` one of `Proven`,
`Refused(reason)` (matched against the compiler's message) or `Pending(issue)`.

### 1.3 What exists (at `a89a2c28fed`)

| Machine | Backend crate (what its header says it lowers) | Simulator | Gate-level | `lang-aot` driver | Halt convention | Driven from `lang-aot` tests today |
|---|---|---|---|---|---|---|
| Intel 8008 | `intel8008-backend`: `const_*`, `ret_*` only | `intel8008-simulator` | `intel8008-gatelevel` | `compile_file_to_intel8008_bin` | `HLT` | compile only |
| Intel 8080 | `intel8080-backend`: `const_*`, `ret_*` only | `intel8080-simulator` | `intel8080-gatelevel` | `compile_file_to_intel8080_bin` | `HLT` | simulator is a dev-dependency |
| Zilog Z80 | `z80-backend`: `const_u8/u16/bool`, two-live `add sub and or xor`, six unsigned `cmp`, `label jmp jmp_if_*` ("WORD03b") | `z80-simulator` | `z80-gatelevel` | `compile_file_to_z80_bin` | `HALT` | compile only |
| Intel 8086 | `intel8086-backend`: same scope as the Z80 backend plus control-flow-aware liveness | `intel8086-simulator` | `intel8086-gatelevel` | `compile_file_to_intel8086_bin` | `HLT` | compile only |
| Intel 8051 | `intel8051-backend`: `const_*`, `ret_*` only | `intel8051-simulator` | `intel8051-gatelevel` | `compile_file_to_intel8051_bin` | reserved opcode `0xA5` (sentinel from the Python simulator) | compile only |
| MOS 6502 | `mos6502-backend`: `const_*`, `ret_*` only | `mos6502-simulator` | `mos6502-gatelevel` | `compile_file_to_mos6502_bin` | `BRK` | compile only |
| Motorola 68000 | `m68k-backend`: `const_*`, `ret_*` only (`D0`) | `m68k-simulator` | `motorola68k-gatelevel` | `compile_file_to_m68k_bin` | `TRAP #15` | compile only |
| MIPS R2000 | `mips-r2000-backend`: `const_*`, `ret_*` only (`v0`) | `mips-r2000-simulator` | `mips-r2000-gatelevel` | `compile_file_to_mips_r2000_bin` | halt convention of the simulator | simulator is a dev-dependency |
| ARM1 | `arm1-backend`: `const_*`, `ret_*` only (`r0`) | `arm1-simulator` | `arm1-gatelevel` | `compile_file_to_arm1_bin` | `SWI #0x123456` | simulator is a dev-dependency |
| ARMv7 | `armv7-backend`: scope not stated in the header; assumed `const_*`, `ret_*` (218 lines) | `armv7a-simulator`, `arm7tdmi-simulator` | `armv7-gatelevel`, `armv7a-gatelevel`, `arm7tdmi-gatelevel` | `compile_file_to_armv7_bin` | (no pseudo-halt documented in the header) | compile only |
| SPARC V8 | `sparc-v8-backend`: `const_*`, `ret_*` only (`%o0`) | `sparc-v8-simulator` | `sparc-v8-gatelevel` | `compile_file_to_sparc_v8_bin` | `ta 0` | simulator is a dev-dependency |
| GE-225 | `ge225-backend`: const, mov, add, sub, neg, six `cmp`, `label jmp jmp_if_*`, `ret`; `call` returns `None` until module relocation | `ge225-simulator` | `ge225-gatelevel` | `compile_file_to_ge225_bin` | `HLT` | compile only |
| IBM 704 | `ibm704-backend` v0.2.0: `const_*` (0-32767), `ret_*` only | `ibm704-simulator` | `ibm704-gatelevel` | `compile_file_to_ibm704_bin` | `HTR` | compile only |
| RISC-V RV32I | `riscv-backend`: full (Nib arithmetic, calls, shifts, `mul`/`div` run in `riscv-simulator`) | `riscv-simulator` | `riscv-gatelevel` | `compile_file_to_riscv32_bin` | (works today) | many Nib programs (`end_to_end_smoke.rs:1063-1123` and neighbours) |

Read this table as of the headers and `Cargo.toml` files, not as a measurement:
which backends handle which CIR ops was read from each crate's top-of-file
comment, and "driven from tests" from a grep of `lang-aot/tests` for simulator
names. RISC-V is the proof that the harness idea works (Nib already runs there on
a simulator).

Two facts that shape the priorities:

1. **Ten of the 13 non-RISC-V backends lower only constants and returns** (the Z80, 8086 and GE-225 backends are the exceptions; the ARMv7 header does not state its scope, and at 218 lines it is the size of the const/return-only crates). For
   them "Nib works" starts with the backend learning `mov`, arithmetic,
   comparisons, branches and calls. That is backend work in the *family* crate
   (ING01 section 6.2: "the work goes into the family backend, so the
   historical-simulator targets gain from it too"), not Nib work.
2. **Nib needs the narrow frontend only where the machine is narrower than the
   value.** On 8-bit and wider targets `u4` is an 8-bit value masked with `0x0F`
   and `u8` is native, so the narrow-mode IIR of ING02 section 3.2 is useful as input
   there too (it carries `u4` and `u8` hints, which the specialiser turns into
   `add_u4`/`add_u8` and the backend masks), but `ingot-legalize`'s register and
   depth limits are per target.

### 1.4 Priorities

Criteria, in order: (1) a roadmap chip needs it (ING01 section 2: Ingot-8 =
8008-class, Ingot-80 = 8080-class, Ingot-51M, Ingot-86, and the three 32-bit
ISAs); (2) the backend is already close, so the slice is short; (3) the simulator
exists and is cheap to drive; (4) it closes a LANG106 Phase 2 row. The owner's
order (2026-12-14): the harness first, **8008 right after it** (Ingot-8 needs it),
then **8086**, then the rest. The Z80 goes in only because it is already close.

| Order | Target | Why | Slice |
|---|---|---|---|
| 1 | harness + **RISC-V RV32I** (already works) | the reference column; proves the harness before any other target uses it | H0 |
| 2 | **8008** | Ingot-8 prerequisite I8-M0 ("Oct through Route B ... measured subset", ING01 line 328); backend is const/return only (176 lines), so this is real backend work, shared with Oct | H1 |
| 3 | **8086** | backend already lowers arithmetic, comparisons and control flow with control-flow-aware liveness; missing are calls and frames | H2 |
| 4 | Z80 (**only because it is already close**) | same WORD03b scope as the 8086 backend | H3 |
| 5 | 8080, 8051, 6502 | 8080: Ingot-80, reuses the Z80 work; 8051: Ingot-51M; 6502: no roadmap chip, cheap 8-bit differential partner | H4, H5, H6 |
| 6 | MIPS R2000, ARM1, ARMv7, SPARC V8 | the 32-bit RISC family (ING01 section 2.2); all `v0`/`r0`/`%o0`-only today; new work is allocator, branches (delay slots on MIPS and SPARC), calls | H7-H10 |
| 7 | m68k, GE-225, IBM 704 | no roadmap chip (GE-225: the BASIC Route-A row is separate; its `call` gap is the same module-relocation work as ING02 section 4.1) | H11, H12, H13 |

Each lane is several PRs (ops, control flow, calls); the table in section 2 gives
the first of each.

### 1.5 Which IIR mode each target uses

ING02 section 3.2 adds an opt-in `Narrow` mode (u4/u8/bool hints) beside today's
`Wide` (everything `i64`). **Which mode each target consumes is open** until the
first slice for it measures what its backend accepts; the proposal is:

| Targets | Proposed mode | Why |
|---|---|---|
| RISC-V RV32I (H0) | `Wide`, as today | already works; the reference column |
| 8008, 8080, Z80, 8051, 6502, 8086 (8-bit and 16-bit) | `Narrow` | `u4` becomes a masked byte and `u8` is native; `i64` cannot be a native width there. Open: the 8086 is 16-bit and may take `Wide` with masks |
| MIPS, ARM1, ARMv7, SPARC (32-bit) | `Wide` first, `Narrow` if a backend refuses `i64` | 32-bit registers hold `u4`/`u8` directly; `i64` is the open question |
| m68k, GE-225, IBM 704 | open | 16/32-bit, 20-bit and 36-bit words; decided in H11-H13 |

### 1.6 Sizes, unknowns and non-goals

Sizes (PR lines including tests, rough): H0 400-700; H1 600-900 (new backend ops
for a const/return-only crate); H2 400-700; H3 300-500; H4-H6 300-600 each;
H7-H10 500-900 each (delay slots on MIPS and SPARC); H11-H13 400-800 each.
Each lane is usually several PRs, so these are per first PR.

Unknowns: which ops each backend really lowers (read from headers, not measured,
section 1.3); whether every simulator can be driven for a register read after
halt; the exit-code truncation lesson for `u8` results (the harness reads
registers, section 1.2); the IIR mode per target (section 1.5); whether the
module-emitter design of ING02 section 4 generalises to the other backends'
relocation (the GE-225 `call` gap suggests yes).

Non-goals: no new chip; no change to the Ingot-4 work of ING02; no deletion of any
backend; no claim for a target without a simulator beyond "emit-only"; `mul`/`div`
helpers (N6) only where a target needs them and only after N0-N5.


---

## 2. Slice plan (other backends)

Same rules as ING02 section 10. Issue titles are proposals; none filed.

| Slice | What | Depends on | Issue (proposed title) |
|---|---|---|---|
| **H0** | `lang-aot/tests/nib_subset_matrix.rs`: the cell grammar of section 1.2, target adapters (halt and result reading), RISC-V column N0-N6 proven, every other target `Pending` | none | `Nib subset matrix: harness and the RISC-V column` |
| **H1** | 8008: backend grows `mov`, arithmetic, compare, branch, call; rows N0-N3 (shared with I8-M0 for Oct) | H0 | `Nib subset matrix: Intel 8008 (with Ingot-8 I8-M0)` |
| **H2** | 8086: calls and frames, `u4` mask, rows N0-N3 | H0 | `Nib subset matrix: Intel 8086` |
| **H3** | Z80: same, only because the backend is already close | H0 | `Nib subset matrix: Z80` |
| **H4** | 8080 | H0, H3 | `Nib subset matrix: Intel 8080` |
| **H5** | 8051 | H0 | `Nib subset matrix: Intel 8051` |
| **H6** | 6502 | H0 | `Nib subset matrix: MOS 6502` |
| **H7** | MIPS R2000 | H0 | `Nib subset matrix: MIPS R2000` |
| **H8** | ARM1 | H0 | `Nib subset matrix: ARM1` |
| **H9** | ARMv7 | H0 | `Nib subset matrix: ARMv7` |
| **H10** | SPARC V8 | H0 | `Nib subset matrix: SPARC V8` |
| **H11** | m68k | H0 | `Nib subset matrix: Motorola 68000` |
| **H12** | GE-225 (calls need module relocation) | H0 | `Nib subset matrix: GE-225` |
| **H13** | IBM 704 | H0 | `Nib subset matrix: IBM 704` |

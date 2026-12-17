# ING07 - Ingot-8: an 8008-compatible subset that runs Oct, built from bricks and checked

**Status:** Draft for owner review. Specification only: no implementation code, no new crates.
Every cell, flop and area figure is an **estimate** and is labelled so; every proof row is a
**plan**. Nothing here is claimed `tested`, `exhaustive` or `checked` yet.
**Issue:** adhithyan15/coding-adventures#20815, "Ingot-8: 8008 subset running Oct" (milestone M6
of epic #20816).
**Spec number.** The epic and ING01 section 3 asked for "ING06, or the next free number".
**ING06 is not a file on `origin/main`, but ING04 and ING05 both reserve it in text** for the
Level 2 bus adapter (`nibble-bus-adapter`), so this spec takes the next free number, **ING07**.
Rename it if the owner prefers; nothing in the repository links to this file yet except the
pointer added to ING01 section 3.
**Parents:** [ING00](ING00-ingot-cpu-family.md) (family, chip contract, guarantee chain, quality
gates), [ING01](ING01-ingot-scaling-roadmap.md) section 3 (Ingot-8 in detail; this spec is the
spec ING01 promised), [ING05](ING05-ingot-brick-kit-v1.md) (the brick kit),
[VER18](VER18-hardware-proofs.md) (proof obligations).
**Precedents followed:** [ING04](ING04-ingot-4x.md) (structure and depth of a chip spec),
[GPU00](GPU00-ingot-g1.md) (slice-plan format), [ING03](ING03-nib-on-historical-backends.md)
(the 8008 backend slices H0 and H1, which this spec depends on), [OCT00](OCT00-oct-language.md),
[OCT01](OCT01-intel-8008-backend.md), [OCT02](OCT02-oct-rust-frontend.md) and
[LANG106](LANG106-retire-compiler-ir-route.md) (the Oct language and its two compile routes).
**Verified against:** `origin/main` at `bf86f8585f9` (2026-12-17), by reading the Rust and Python
sources named below and by running the measurement of section 3 (reproducible from Appendix A).
**Tracking:** GitHub issues, not this file.

---

## 0. The one-paragraph version

Ingot-8 is the second rung of the Ingot ladder: an 8-bit CPU that executes the subset of the 8008
instruction set that the Oct compiler emits (plus the few regular instructions the decoder gets
for free), with its **memory and I/O outside the netlist** behind a multiplexed bus and a stated
memory contract. It is built from kit bricks wherever ING05 has them and from a handful of new
bricks where it does not. It is checked the way Ingot-4 is (VER18): blocks exhaustively or by
SAT with sabotage controls, a reset proof, inductive invariants, and a whole-CPU refinement
against an executable ISA model, `ingot8-isa`, with the memory as a cut port. Oct programs run
three ways in lock-step: the netlist, the ISA model, and the two existing Rust reference
simulators. The headline results of this draft are three findings that change the plan:

1. **There is no Oct-to-8008 path today that compiles real programs.** The Rust route
   (`oct-iir-compiler` to `intel8008-backend`) rejects every 8008 intrinsic and its back end emits
   `const` and `ret` only; the route that does compile Oct (Python `oct-ir-compiler` into the
   Rust `ir-to-intel-8008-compiler`) is being retired (LANG106), **silently drops Oct's `|`, `^`
   and `~`**, and **encodes `out(port, v)` so that it executes as a different instruction** on
   both reference simulators (section 3.4). The driver of section 8 is therefore real compiler
   work, not wiring.
2. **The measured opcode set is small** (24 assembler mnemonics, 47 distinct opcode bytes, over 92
   Oct programs), but the *complete* hardware subset the plan proposes is **185 of the 193**
   first bytes the oracles define, because the decoder gets the regular instructions for free
   (section 3.6).
3. **The epic's claim that this is "the last rung where every block can still be checked
   exhaustively at full width" is true only for the combinational blocks.** The stack, register
   file, program counter and bus multiplexer already exceed the enumeration limits (section 6.2),
   and a 9-clock instruction exceeds the engine's refinement bound `MAX_REFINE_K = 8`
   (section 6.5).

```
                                  Ingot-8 (this spec)
   Oct source
      |  oct-iir-compiler (8008 profile)  -> IIR -> aot specialise -> intel8008-backend      (section 8)
      v
   image: ROM 0x0000..0x1FFF code, RAM 0x2000..0x3FFF statics   -----+
                                                                      |  loaded into external memory
        +---------------------- Ingot-8 netlist (HNL) ---------------+|
        |  regs A..L  flags  alu  rotate  decode  seq  bus-mux8      ||   uo_out: addr / write data
        |  push-down stack (8 x 14, word 0 is the PC)                ||<--ui_in : read data
        +------------------------------------------------------------+|   uio  : phase, W, READY, status
                                                                      v
        ROM + RAM + 8 input ports + 24 output ports  = a "cut" (contract, no rung)   (section 4.3)

   checked against:  ingot8-isa (BvDomain)  <-- differential -->  intel8008-simulator, intel8008-gatelevel
```

---

## 1. Name, licence, and what "8008-compatible" means here

1. **Name.** The product is **Ingot-8**. The words "Intel", "8008" and the vendor's other marks
   are never a product name, a crate name of ours, or `info.yaml` content (ING00 section 1). This
   file says "8008-compatible subset" for the instruction set and refers to the existing crates
   (`intel8008-simulator` and the rest) by their paths because those are their names. Licence:
   **MIT**, for every crate, program and the Tiny Tapeout package (ING00 section 1 item 5). A
   trademark search on "Ingot" is still an **owner action** (ING00 section 1 item 4).
2. **What defines "compatible".** As in ING04 section 1, the definition is operational: **the two
   Rust oracles are our definition of the instruction set**, `intel8008-simulator` (behavioural,
   spec 07f) and `intel8008-gatelevel` (07f2). Ingot-8 does what the oracles do on every defined
   instruction it implements, under a named profile (section 3.5). Where the oracles disagree
   with each other, with the assembler, or with Oct's documentation, that is a *finding*
   (section 3.4), resolved by an owner decision, never by editing an oracle inside a netlist PR
   (ING00 section 8).
3. **Silicon is not claimed.** The encoding the oracles implement is **not** verified here to
   equal the encoding of the historical part: it is an 8080-style layout (`MOV` in group `01`,
   `HLT` at `0x76` and `0xFF`, `IN` at `01 PPP 001`; section 3.4 finding F8). The repository
   contains no copy of the historical data sheet. "Compatible" therefore means "compatible with
   the repository's oracles", and the README and tape-out text must say so. No electrical,
   timing or pinout equivalence is claimed.
4. **Rust only.** Everything this spec proposes is Rust. The Python `hardware-vm` HNL simulator
   and `nibble4-netlist` are a frozen earlier lane and are not used. The one Python program that
   appears below, `oct-ir-compiler`, is **only the measurement source** for section 3 (it is the
   only existing producer of compiler IR from Oct); nothing the spec proposes depends on it.

---

## 2. What exists today (inventory, by path)

Everything in this table was read, not recalled. "Not present" means a search of the tree found
nothing.

| Item | Path | What it is, as read |
|---|---|---|
| Behavioural oracle | `code/packages/rust/intel8008-simulator/src/lib.rs` | `Simulator::{load_program, step, run, snapshot, reset}`; `Trace` (address, raw bytes, mnemonic, `a_before/after`, flags, memory address and value); `Intel8008State` (registers[8], 16 KiB memory, `stack[8]`, `stack_depth`, flags, halted, 8 input and 24 output port latches); `Intel8008Error::{UnknownOpcode, TruncatedInstruction, Halted, ProgramOutOfRange, ...}`. Every failure is detected before state changes (spec 07f). |
| Gate-level oracle | `code/packages/rust/intel8008-gatelevel/src/{cpu,decoder,alu,registers,pc,stack,state,bits}.rs` | `GateLevelCpu` with the same public API. `FLIP_FLOP_COUNT = 131_504`. **It depends on the simulator crate for its types** (`Flags`, `Trace`, `Intel8008Error`, `Intel8008State`), so the two oracles share types but not logic. |
| Oracle conformance | `.../intel8008-simulator/tests/completion_contract.rs`, `.../intel8008-gatelevel/tests/completion_contract.rs` | All 256 first bytes classified; fetch widths checked; gate-level compared with the functional oracle. |
| Assembler | `code/packages/rust/intel-8008-assembler/src/lib.rs` | `assemble(text) -> Result<Vec<u8>, AssemblerError>`; two passes; resolves **code labels only** (no data or `EQU` directive); also the pseudo-mnemonics `JTZ JFZ JTC JFC JTP JFP ...`. |
| Packager | `code/packages/rust/intel-8008-packager` | Exists (Intel HEX). Not read for this spec. |
| Encoder / Route B backend | `code/packages/rust/intel8008-encoder/src/lib.rs`, `code/packages/rust/intel8008-backend/src/lib.rs` | Encoder: constants `HLT = 0x76`, `RET = 0x07`, `MVI_A`, `JMP`, `CAL` and `encode_mvi_a/jmp/cal`. Backend (176 lines): lowers only `const_*` (one 8-bit immediate into `A`) and `ret_*` / `ret_void` (to `HLT`); **everything else returns `BackendError::UnsupportedOp`**. |
| Route A back half | `code/packages/rust/ir-to-intel-8008-compiler/src/{lib,codegen}.rs`, `code/packages/rust/intel-8008-ir-validator` | `IrToIntel8008Compiler::compile(&IrProgram) -> Result<String, Vec<IrValidationError>>`; the validator (`IrValidator`, six rules including a static call-depth rule that rejects recursion). Listed in LANG106 as Route A, **to be deleted**. |
| Oct front end, Rust | `code/packages/rust/{oct-lexer,oct-parser,oct-type-checker,oct-iir-compiler}` (0.9.0) | Oct to `interpreter_ir::IIRModule`. **Every 8008 intrinsic except `out` is `OctError::Unsupported8008Intrinsic`; `out(port, v)` lowers to `call_builtin "print_i64"`** (`compile_intrinsic`, `oct-iir-compiler/src/lib.rs`). |
| Oct front end, Python (Route A) | `code/packages/python/oct-ir-compiler` | The **only** producer of `compiler_ir::IrProgram` from Oct. Frozen by LANG106 (no new dependents). **There is no `oct-ir-compiler` in Rust.** |
| AOT driver | `code/packages/rust/lang-aot/src/lib.rs` | `compile_file_to_intel8008_bin(src, out, language)`: IIR, then `aot_core::infer` and `aot_specialise`, then `intel8008_backend::compile` per function. So a real Oct file reaches the 8008 backend today, but only the `const`/`ret` subset survives it. |
| Kit, combinational | `code/packages/rust/hnl-bricks-comb/src/{arith,select}.rs` | `half_adder`, `full_adder`, `ripple_adder`, `incrementer`, `decrementer`, `subtractor`, `equal`, `is_zero`, `equals_const`, `mux_tree`, `decoder`, each in inline / `_module` / `_inst` forms. |
| Kit, sequential | `code/packages/rust/hnl-bricks-mem/src/seq.rs` | `register`, `regfile` (`RegFileCfg { regs, width, read_ports, write_ports }`, `regs` need not be a power of two), `up_counter`, `stack` (`StackCfg { depth, width }`: a **pointer-indexed ring with no full or empty tracking**, "exactly how the 4004's 3-deep call stack behaves"). |
| Brick kit core | `code/packages/rust/brick-kit/src/{key,registry,lock,check,...}.rs` | ING05 slice K1a (implemented). |
| Proof engine | `code/packages/rust/hw-proof/src/{domain,limits,refine,refine_prove,induct,enumerate,miter,mutate,brick,...}.rs` | `BvDomain` is in `domain.rs`. Limits (`limits.rs`): `MAX_ENUM_BITS = 30`, `MAX_ENUM_WORK = 2^30`, `MAX_STATE_BITS = 1024`, `MAX_REFINE_K = 8`, `ROUTE_MAX_CONFLICTS = 50_000`. |
| Lock-step | `code/packages/rust/cpu-lockstep/src/{state,oracle,adapters,runner,mutation}.rs` | **`ArchState` is 4004-shaped**: `REGISTER_COUNT = 16`, `STACK_DEPTH = 3`, a 4-bit-style `acc`. The `Oracle` trait (`reset`, `load`, `step`, `state`) is chip-generic. |
| Ingot-4 chip, as the pattern | `code/packages/rust/{ingot4-isa,ingot4-netlist,ingot4-oracles}`, `code/programs/rust/{ingot4-proofs,ingot4-golden}`, `code/specs/ISA-ingot4-step-model.md`, `code/specs/data/ingot4/golden/` | `Isa::step<D: BvDomain>`, `concrete` / `symbolic` / `defect` / `oracle` modules; block builders; netlist oracle; proofs program with receipts; golden corpus with `gen` and `check`. |
| Ingot-G1, as the second pattern | `code/packages/rust/{ingotg1-isa,ingotg1-netlist}` | `lane_step` and `array_step` on `BvDomain`, assembler, validator. |
| RAM oracle for the memory model | `code/packages/rust/block-ram` | The independent behavioural RAM that ING05 names as the oracle of `ram-model`. |
| **Not present** | | `ingot8-*` crates; `brick-models`, `brick-proofs`, `hnl-bricks-io`, `hnl-bricks-bus` (ING05 plans them); any `*.oct` file anywhere in the repository (Oct sources live only inside tests and specs); an `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla` or `isa-table` brick; an Oct-to-8008 driver. |

---

## 3. Scope, measured rather than guessed

### 3.1 The question and the method

ING01 section 3.2 and ING04 section 1 set the rule: the subset is **measured from compiler
output**, never chosen from a datasheet. The question is: *which first-byte opcodes does the Oct
compiler actually put into an image?*

ING01 section 3.2 expected an Oct-to-8008 path to measure ("Route B at parity with Route A").
**It does not exist** (section 2, row "Route B backend"; section 0 finding 1). So the measurement
uses the one route that does compile Oct, with the compiler IR hop crossing a language boundary
(this is a *measurement*, not a proposal; the spec proposes nothing in Python):

```
 Oct source (93 distinct programs)
   |  Python: oct_parser.parse_oct -> oct_type_checker.check_oct -> oct_ir_compiler.compile_oct(.., INTEL_8008_IO)
   |  Python: compiler_ir.print_ir                                   (IR text, one .ir file each)
   v
 Rust: compiler_ir::parse_ir                                         (code/packages/rust/compiler-ir)
   |  ir_to_intel_8008_compiler::IrToIntel8008Compiler::compile      (assembly text; Route A back half)
   |  data labels given RAM addresses from 0x2000 in the tool        (the Rust assembler cannot, finding F5)
   |  intel_8008_assembler::assemble                                  (image bytes)
   v
 Rust: static sweep of the image (instruction length rule copied from the simulator)
       dynamic run on intel8008_simulator::Simulator (two input-port stimuli, 200,000-step bound)
```

**Where the 93 programs come from.** Every string constant containing `fn main` in
`code/packages/python/oct-ir-compiler/tests/test_oct_ir_compiler.py` (114 occurrences, 93
distinct). That file's category 20 holds the complete examples of OCT00; the rest are
construct-level snippets (one operator, one intrinsic, one loop). **They are unit-test programs,
not application programs.** So the *set* of opcodes is meaningful (it is a floor: every construct
the compiler has a test for), but **the counts are not a workload profile** (the dynamic counts
are dominated by a few busy loops). Oct sources that exist elsewhere (OCT00 section examples,
the Rust tests of `oct-iir-compiler`, the READMEs) overlap this set and were not added. No `.oct`
file exists in the repository.

How to re-run, with the three small scripts and the commands: Appendix A.

### 3.2 Result: what compiled

| Stage | Count |
|---|---:|
| distinct Oct programs | 93 |
| compiled to IR (Python) | 93 |
| accepted by the Rust code generator | 92 |
| rejected by the Rust code generator | 1 (`p079`: needs more than 6 virtual registers; the `register_count` rule; "v6+ requires spilling") |
| assembled | 92 (after the tool supplies data addresses; **7 fail without that**, finding F5) |
| image bytes, total / largest | 2,577 / 108 |
| dynamic runs (2 stimuli each) | 184 runs: 178 reached `HLT`, 6 hit the step bound (the `loop {}` programs), 0 simulator errors |
| static sweep: bytes the oracle's length rule calls undefined | 0 |

### 3.3 Result: the opcode set

**Assembler mnemonics emitted** (static count over the 92 images' assembly; 24 mnemonics):

| Family | Mnemonics (count) |
|---|---|
| moves | `MOV` 312, `MVI` 574 |
| ALU, register form | `ADD` 308, `ADC` 3, `SUB` 2, `SBB` 2, `ANA` 2, `ORA` 1, `CMP` 18 |
| ALU, immediate form | `ACI` 3, `CPI` 17 |
| control flow | `JMP` 27, `JTZ` 30, `JTC` 5, `JFP` 1, `CAL` 102, `RFC` 119 (used as the unconditional return; see F7), `HLT` 92 |
| rotates | `RLC` 2, `RRC` 1, `RAL` 2, `RAR` 2 |
| ports | `IN` 8 (ports 0, 3, 5, 7), `OUT` 20 (ports 0, 1, 3, 8) |

**Emit sites in the code generator** (read from `ir-to-intel-8008-compiler/src/lib.rs`, the
closed set of mnemonics the back half can ever print; 27 mnemonics): the 24 above plus **`ADI`,
`ANI`, `JFZ`** (emitted for `ADD_IMM`, `AND_IMM`, `BRANCH_NZ`, none of which the corpus reaches
in a form that survives).

**Opcode bytes in the images** (47 distinct; `s` = static count, `p` = programs, `d` = dynamic
count over the two stimuli; the mnemonic is what `intel8008-simulator` itself decodes the byte
to):

| Byte | Decodes to | s | p | d | Byte | Decodes to | s | p | d |
|---|---|---:|---:|---:|---|---|---:|---:|---:|
| `0x00` | INR B (see F4) | 11 | 11 | 22 | `0x7c` | JMP | 27 | 17 | 464098 |
| `0x02` | RLC (also `OUT 1`, F4) | 9 | 8 | 524 | `0x7d` | MOV A,L | 1 | 1 | 2 |
| `0x03` | RFC (the return) | 119 | 92 | 13098 | `0x7e` | CAL | 102 | 92 | 13106 |
| `0x06` | MVI B (also `OUT 3`) | 94 | 92 | 188 | `0x81` | ADD C | 297 | 92 | 118728 |
| `0x0a` | RRC | 1 | 1 | 2 | `0x83` | ADD E | 2 | 2 | 4 |
| `0x0e` | MVI C | 161 | 69 | 18218 | `0x84` | ADD H | 4 | 2 | 38 |
| `0x10` | INR D (`OUT 8`, F4) | 2 | 2 | 50000 | `0x86` | ADD M | 5 | 4 | 12910 |
| `0x12` | RAL | 2 | 2 | 18 | `0x8b` | ADC E | 3 | 3 | 6 |
| `0x1a` | RAR | 2 | 2 | 18 | `0x91` | SUB C | 1 | 1 | 10 |
| `0x26` | MVI H | 11 | 7 | 25822 | `0x93` | SUB E | 1 | 1 | 2 |
| `0x2e` | MVI L | 11 | 7 | 25820 | `0x9b` | SBB E | 2 | 2 | 4 |
| `0x3e` | MVI A | 297 | 92 | 130496 | `0xa3` | ANA E | 2 | 2 | 4 |
| `0x41` | IN 0 | 5 | 5 | 50022 | `0xb7` | ORA A | 1 | 1 | 2 |
| `0x44` | JTC | 5 | 5 | 10 | `0xb8` | CMP B | 2 | 2 | 4 |
| `0x4c` | JTZ | 30 | 17 | 15540 | `0xb9` | CMP C | 9 | 7 | 1308 |
| `0x4f` | MOV C,A | 48 | 35 | 90002 | `0xba` | CMP D | 2 | 2 | 4 |
| `0x57` | MOV D,A | 92 | 70 | 77152 | `0xbb` | CMP E | 5 | 5 | 10 |
| `0x58` | JFP | 1 | 1 | 2 | `0xcc` | ACI | 3 | 3 | 12906 |
| `0x59` | IN 3 | 1 | 1 | 2 | `0xfc` | CPI | 17 | 13 | 14224 |
| `0x5f` | MOV E,A | 47 | 40 | 136 | `0xff` | HLT | 92 | 92 | 178 |
| `0x67` | MOV H,A | 26 | 24 | 76 | `0x77` | MOV M,A | 6 | 5 | 12910 |
| `0x69` | IN 5 | 1 | 1 | 2 | `0x7a` | MOV A,D | 72 | 54 | 78836 |
| `0x6f` | MOV L,A | 3 | 3 | 6 | `0x7b` | MOV A,E | 17 | 11 | 110 |
| `0x79` | IN 7 (also `MOV A,C`, F8) | 1 | 1 | 2 | | | | | |

**Reading the table.** The images use only **seven** of the eight register names as moves'
destinations in practice (`MOV x,A` for `B..M`; `MOV A,r` for `D`, `E`, `L`), and reach the
memory pseudo-register only as `MOV M,A` (`0x77`) and `ADD M` (`0x86`): the generator **never**
emits `MOV A,M` because that byte is `CAL` in the oracles (F8). No instruction in the corpus is
`INR`, `DCR`, `XRA`, `ORA r` (except `ORA A`), `RST`, a conditional call, a conditional return, a
`JFS`/`JTS`/`JTP`/`JFC`/`JFZ`, or an immediate `ADI`, `SUI`, `SBI`, `ANI`, `XRI`, `ORI`
(`0x00` and `0x10` that look like `INR` are the F4 aliases).

### 3.4 Findings: where the existing code surprised us

Marked **V** (verified by running), **S** (verified by reading source). IDs are used throughout.

| # | Finding | Evidence | Consequence |
|---|---|---|---|
| **F1** | **The Rust Oct front end cannot produce 8008 programs.** Eight of the ten 8008 intrinsics (`in`, `adc`, `sbb`, `rlc`, `rrc`, `ral`, `rar`, `carry`, `parity`) are `Unsupported8008Intrinsic`; `out(port, v)` becomes `call_builtin "print_i64"` and ignores the port (`compile_intrinsic`; pinned by `oct_8008_intrinsic_reports_frontend_error` in `lang-aot`). OCT02 listed this as a V1 non-goal. | S | The Oct 8008 profile (slice I8-07) is new front-end work, not a flag |
| **F2** | **The Rust 8008 backend compiles only `const_*` and `ret_*`.** `lang_aot::compile_file_to_intel8008_bin` therefore succeeds on a constant program and returns `UnsupportedOp` for anything with an add. | S | ING03 H1 is a prerequisite (section 9) |
| **F3** | **Route A silently drops Oct's `\|`, `^` and `~`.** `IrToIntel8008Compiler::emit` has no arm for `IrOp::Or`, `Xor` or `Not`; the fall-through prints `; unsupported opcode: OR` as an assembly comment and continues. Measured: **4 of the 92 compiled programs** (`p023` `\|`, `p024` and `p076` `^`, `p025` `~`) assemble to images that **contain no instruction for the operator**. | V | A program using these operators is miscompiled with no diagnostic; the Ingot-8 subset must contain `ORA`, `XRA`, `XRI` (section 3.6) and the Route B backend must emit them |
| **F4** | **`out(port, v)` executes as a different instruction.** The assembler encodes `OUT p` as the byte `p << 1`. Both oracles decode `OUT` only for `00 DDD 010` with `DDD >= 4`, with port `(opcode >> 1) & 0x1F`; so only **ports 17 (`0x22`) and 21 (`0x2A`)** are reachable (25 and 29 decode but fall outside the 24 latches and write nothing). The assembler's own comment says "only ports 17 and 21 are reliably simulator-compatible". OCT00 documents ports 0 to 23 and its examples use `out(0, ..)` and `out(1, ..)`. Measured in the corpus: `OUT 0` assembles to `0x00` (= `INR B`, which corrupts the constant-zero register `B`), `OUT 1` to `0x02` (= `RLC`), `OUT 3` to `0x06` (= `MVI B,imm`, which swallows the next byte), `OUT 8` to `0x10` (= `INR D`). | V + S | Oct's documented output surface cannot run on the oracles' encoding; **owner decision O1** |
| **F5** | **The Rust route has no data layout.** `IrProgram.data` is used by the validator for a size check only; `generate` ignores it and the assembler has no data label or `EQU`. Every static (`LOAD_ADDR`) leaves `hi(X)` / `lo(X)` undefined: **7 of 93 programs fail to assemble** (`p014 p015 p070 p071 p072 p073 p077`). OCT01 specifies statics from `0x2000` and an initializer block; the Rust code does neither. | V | The driver must lay out RAM itself (slice I8-08) |
| **F6** | **Register pressure.** More than six virtual registers is rejected (1 of 93). Documentation disagrees with itself about the register map: the Python `oct-ir-compiler` README says `v2` maps to `B`; OCT01 says `0 -> B ... 3 -> E`; the Rust code generator's `preg` is `v0=B, v1=C, v2=D, v3=E, v4=H, v5=L` (and `H`, `L` double as the memory pointer). The code is what was measured. | V + S | The Route B allocator is a fresh design (ING03 H1) |
| **F7** | **Three encodings of "return", two of "halt".** The encoder's `RET` constant is `0x07`, which both oracles decode as `RTC` (return if carry **set**); the assembler's `RET` is `0x03`, i.e. `RFC` (return if carry clear), correct only because the generator emits `MVI A,0; ADD C` first, which clears carry; the oracles' own unconditional `RET` is `0x3F`. `HLT` is `0x76` in the encoder and `0xFF` in the assembler; both halt in both oracles. | S | Ingot-8 implements all of them (they are oracle-defined); the driver picks one per instruction (section 8) |
| **F8** | **The oracles' opcode map has holes in `MOV`.** 193 of 256 first bytes are defined, 63 are not (`UnknownOpcode`: `04 0c 14 1c 24 2c 34 3c c0..c3 c5..cb cd..d3 d5..db dd..e3 e5..eb ed..f3 f5..fb fd fe`). Group `01` is shared: `MOV r,r` has only **37** valid slots because `01 DDD 001` is `IN`, `01 DDD 0x0` with `DDD <= 3` is a conditional jump or call, `0x7C` is `JMP`, `0x7E` is `CAL`, `0x76` is `HLT`. So `MOV A,C` (`0x79`) is `IN 7`, `MOV A,H` (`0x7C`) is `JMP`, `MOV A,M` (`0x7E`) is `CAL`. The code generator knows (`load_a` uses `MVI A,0; ADD r`). Both oracles agree on all 256 bytes (`completion_contract.rs`). | V + S | The decoder is an *irregular* table, not a field decode; the `decode-pla` brick generated from `isa-table` is the right tool |
| **F9** | **Conditional returns alias.** `00 DDD 011` and `00 DDD 111` use `DDD & 3` as the condition, so `0x23` is `RFC` as well as `0x03`; `0x3F` is the unconditional `RET`. 15 opcode bytes mean "conditional return". | S | The ISA table lists aliases; the decoder must treat bit 5 as "don't care" for returns |
| **F10** | **`IN` and `OUT` are port-decoded in the opcode.** `IN` has 8 opcodes (ports 0..7), `OUT` 4 (17, 21, 25, 29), of which two write a latch. Ports are *environment*, not CPU. | S | Ports are part of the bus cut (section 4.3) |
| **F11** | **Reset state.** `reset()` zeroes registers, the stack, depth, flags (so `parity = false` although the parity of zero is even) and the output latches; it keeps memory and input latches. `run()` clears memory first. | S | The ISA model's `Init` and the reset proof use exactly this state |
| **F12** | **The stack is a rotating shift register, not a ring.** `stack[0]` is the PC; `CAL` shifts every entry deeper and loses `stack[7]`; `RET` shifts up and **writes `0` into `stack[7]`**; `stack_depth` saturates at 7 and stops at 0, but the shifts happen regardless. The kit `stack` brick is a pointer ring with no zeroing and no depth. They agree on return addresses up to 7 deep and differ on overflow history and on underflow. Both oracles expose all eight words in `Intel8008State`. | S | Section 4.1 and question Q6 |
| **F13** | **An instruction that crosses `0x3FFF` is an error in both oracles** (`TruncatedInstruction`); a 14-bit program counter wraps. | S | Section 4.1 (decision), question Q9 |
| **F14** | **`cpu-lockstep`'s `ArchState` is 4004-shaped** (16 registers, 3-deep stack, `acc`). | S | Slice I8-05 |
| **F15** | **The oracle's flop count includes the memory.** `FLIP_FLOP_COUNT = 131_504 = 16,384 x 8 (memory) + 432`; and `432 = 56 (regs) + 4 (flags) + 112 (stack, 8 x 14) + 3 (depth) + 1 (halt) + 256 (8 input + 24 output port latches)` by arithmetic from the module sources. Without the ports, the **architectural state is 176 flops**. | S + arithmetic | Section 4.1 |
| **F16** | **`MAX_REFINE_K = 8`** (`hw-proof/src/limits.rs`). A three-clock bus cycle makes the longest instruction 9 clocks. | S | Section 6.5, question Q4 |
| **F17** | **Recursion is rejected statically** by `intel-8008-ir-validator` (`check_call_depth`; "recursive call graphs are caught first and always rejected"), and nesting beyond 7 is an error. The Rust Oct front end supports recursion (the LANG VM has no such limit). | S | The Oct 8008 profile must refuse recursion with a precise error (section 8) |

### 3.5 The oracle profile (what "defined" means for Ingot-8)

| Item | Ingot-8 behaviour | Source |
|---|---|---|
| Register file | `A B C D E H L` 8-bit; `M` is memory at `{H[5:0], L}` (14 bits; `H[7:6]` ignored) | `hl_address` |
| Flags | `CY Z S P`. `Z = (result == 0)`, `S = result[7]`, `P = even parity` (true when the number of ones is even); ALU ops set all four; **`INR`/`DCR` leave `CY` alone**; `ANA XRA ORA` clear `CY`; `SUB SBB CMP` set `CY` to **borrow** | `compute_flags`, `alu_op` |
| Rotates | `RLC RRC` rotate `A` and set `CY` to the bit that moved; `RAL RAR` rotate through `CY`; **no Z/S/P update** | `rlc`, `ral`, ... |
| `PC` | 14 bits; `JMP/CAL` targets use 8 low bits and `addr_hi & 0x3F` | `step` |
| Stack | the 8-word rotating stack of F12, depth saturating at 7 | `push_and_jump`, `pop_return` |
| Conditions | `C Z S P` = `ccc` 0..3; `F` forms jump when the flag is clear, `T` forms when set | `condition_met` |
| Halt | `0x76` and `0xFF`: `halted` is set; a further step is `Halted` | `step` |
| I/O | `IN p` loads `A` from port `p` (0..7); `OUT` decodes per F4 | `step` |
| Undefined byte | `UnknownOpcode`, **state unchanged** | `instruction_length` |

### 3.6 The subset: decisions, and the reason for each

**Three tiers.**

| Tier | Contents | Why it is in |
|---|---|---|
| **M, measured** | the 24 mnemonics of section 3.3 and the three more emit sites (`ADI`, `ANI`, `JFZ`) | the compiler emits them |
| **N, needed** | `ORA r`, `XRA r`, `XRI`, `ORI`, `ANI`, `ADI`, `SUI`, `SBI` and the remaining `J`/`C`/`R` conditions | Oct's `\|`, `^`, `~`, unsigned compare and borrow need them once F3 is fixed (a `~x` is `XRI 0xFF`; this is **inferred**, not measured, and the driver slice must confirm it); every flag has to exist anyway because `parity()` reads `P` and the corpus branches on `Z` and `CY` |
| **R, regular** | everything else that the decoder gets for free: `INR`/`DCR` (including the `M` forms), `MOV` to and from `M`, `MVI M`, all eight conditions for jumps, calls and returns, `IN` ports 0..7, the four `OUT` opcodes | the instruction word is decoded by fields; leaving one row out costs a special case rather than saving a gate; the lock-step stream generator (section 7) needs a rich set; hand-written directed tests use them |

**Implemented: 185 of the 193 oracle-defined first bytes.**

| Class | Opcodes | Bytes | Cycles (section 4.4) |
|---|---:|---:|---|
| `MOV` (37 valid slots, F8) | 37 | 1 | 1; 2 if it touches `M` |
| `MVI r` / `MVI M` | 8 | 2 | 2; 3 for `M` |
| `INR` / `DCR` (`r`, `M`) | 16 | 1 | 1; 3 for `M` (read-modify-write) |
| ALU register form, 8 operations x 8 sources | 64 | 1 | 1; 2 for `M` |
| ALU immediate form | 8 | 2 | 2 |
| rotates `RLC RRC RAL RAR` | 4 | 1 | 1 |
| `IN` (8) and `OUT` (4) | 12 | 1 | 2 |
| `JMP`, 8 conditional jumps | 9 | 3 | 3 |
| `CAL`, 8 conditional calls | 9 | 3 | 3 |
| `RET` and the 15 conditional-return aliases (F9) | 16 | 1 | 1 |
| `HLT` (`0x76`, `0xFF`) | 2 | 1 | 1, then stopped |
| **Implemented total** | **185** | | |
| `RST` (8, `00 AAA 101`) | 8 | 1 | **left out** |
| undefined (F8) | 63 | | **fault** |

**Deliberately left out, and why.**

* **`RST` (8 opcodes).** It is a one-byte call to a fixed address, the 8008's interrupt entry. Oct never
  emits it, the start-up interrupt is deferred to the 8080-class chip (ING01 section 3.2), and
  leaving it out removes a constant-address load into the program counter. Cost of leaving it:
  these 8 bytes are *defined by the oracles* and *unimplemented here*, so the lock-step runner
  must classify them `defined-unimplemented` and the stream generator must not emit them.
* **Interrupts, `INT`, `READY`-less operation, and any timing equivalence.** Not modelled.
* **The 63 undefined first bytes.** See below.

**What happens on an unimplemented opcode (`RST` or one of the 63 undefined bytes).** The core
**faults**: the `FAULT` and `HALTED` flops are set, **no architectural state changes** (the
program counter is not advanced, which the sequencer guarantees by deciding "defined" from the
fetched byte before the increment; section 4.4), the bus goes idle and the `FAULT` pin rises.
Only reset leaves the state. This reproduces the oracles' atomic `UnknownOpcode` (state
unchanged) and adds one visible flop so a board can tell a fault from `HLT`. The ISA model's
`step` returns `fault = 1` and the state with `halted = fault = 1` and everything else
unchanged. A `NOP`-style decode was considered and rejected: it would silently run a program that
the oracles refuse.

---

## 4. Microarchitecture

### 4.1 State, datapath and the stack

| State | Width | Flops | Notes |
|---|---:|---:|---|
| `A B C D E H L` | 7 x 8 | 56 | one register file, 2 read ports, 1 write port; `M` (code 6) is not storage |
| flags `CY Z S P` | 4 | 4 | reset to 0 (F11) |
| stack words 0..7 | 8 x 14 | 112 | **word 0 is the program counter** |
| stack depth | 3 | 3 | saturating 0..7 |
| `HALTED`, `FAULT` | 2 | 2 | |
| **Architectural total** | | **177** | the oracles' 176 (F15) plus `FAULT` |
| microarchitectural: `IR` (8), operand latch (8), bus phase (2), cycle index (2), `READY` synchroniser (2) | | 22 | invisible to the ISA model |
| **Total (estimate)** | | **about 200** | ING01 section 3.3 said "roughly 230"; the difference is that this design needs no address-high latch and no output register |

**Datapath.** 8 bits wide. The ALU adds, subtracts and logic-combines `A` with a second operand
chosen from a register, `M` (the latched read data) or the immediate (the same latch). `PC` and
the return stack are one 8 x 14-bit shift structure plus a 14-bit incrementer on word 0 (for the
byte fetches) and a load path for jump and call targets.

**The stack decision (question Q6).** The oracles expose all eight words and the depth
(`Intel8008State`), and F12 shows the real semantics are a *rotating* stack with zero-fill on
return. Default: **a literal push-down shift register** (new brick `pushdown-stack`, depth 8,
width 14) so the abstraction function is the identity on the 112 + 3 stack bits and the overflow
and underflow behaviour is bit-for-bit the oracles'. The alternative is the existing kit `stack`
(a 7-slot ring plus a separate 14-bit `PC` register: 98 + 14 flops, 7:1 read mux). It is smaller
to *build*, but its abstraction function must unrotate the ring and the zero-on-return rule needs
an extra write, so the refinement proof is harder; and it does not match the oracles' observable
stack words. An **inductive invariant** the identity realisation will need and the proof should
confirm: **`stack[i] = 0` for every `i > depth`** (plan; section 6.4).

**Reset.** Asynchronous, every state flop to 0 (the oracles' reset, F11): `PC = 0`, all stack
words 0, depth 0, flags 0 (including `P = 0`), registers 0, `HALTED = FAULT = 0`, phase `T1`,
cycle index 0.

**The `0x3FFF` boundary (F13, question Q9).** The oracles reject an instruction that would cross
the end of memory. The netlist's 14-bit counter wraps. Default: **the netlist wraps; the ISA model
wraps (the same arithmetic); the lock-step corpus never runs there; the difference is recorded as
an `OBSERVED:` finding** (ING04's F8 precedent). The alternative (fault on the carry-out of the
fetch incrementer) cannot be atomic, because earlier bytes of the instruction have already moved
the program counter.

### 4.2 Memory: external, and why

All code and data live **outside** the netlist, in one 16 KiB, 14-bit-addressed space, exactly as
both oracles model it (one array serves fetch and data). Deployment convention from OCT01:
`0x0000..0x1FFF` is ROM (code and the static initializer), `0x2000..0x3FFF` is RAM (statics). The
chip does not know the split.

* **Why not on die.** The oracle's own flop count is dominated by 131,072 memory flops (F15). One
  tile of 130-odd flops per 16 bytes puts even the 8 KiB of statics out of reach, and ING05 caps
  `ram-flops` at 1,024 state bits (`MAX_STATE_BITS`, 2.9) so a checked on-die RAM is at most 128
  bytes. The Oct corpus uses at most a handful of statics (7 of 93 programs use any). The honest
  default is therefore **no RAM and no ROM on die**.
* **The cut.** Memory is a *port cut* (ING00 section 2, rung 2): the proof sees the netlist's bus
  outputs and takes the read data as a free input constrained only by the contract. The contract
  is two assumption ids, **proposals** (they are not checked results and carry no rung):
  `gate.memory.external-ram-contract` (ING01 section 3.4: a read returns the value of the last
  write to the same address, or the loaded image if none; this is the ING05 `sram-port` +
  `ram-model` contract, oracle `block-ram`) and `gate.memory.external-rom-combinational` (ING00
  section 6.2, extended to "answers within the bus cycle"); both are discharged **per deployment**
  by a port-cut statement, not by this repository's proofs. I/O ports are part of the same cut:
  the 8 input ports and 24 output latches are environment (F10), modelled by a `port-model`.
* **Optional later: an on-die RAM window** (128 bytes of `ram-flops` at `0x2000`) is Ingot-8M's
  business (ING01 section 5), not part of this spec's default (question Q8).

### 4.3 Bus and pin model

**The bus cycle.** One *bus cycle* is three clocks, `T1`, `T2`, `T3`; `T3` repeats while the
`READY` input is low. An instruction is one to three bus cycles.

```
 clock:        T1            T2                      T3                 (T3 repeats while READY = 0)
 uo_out[7:0]   addr[7:0]     {type[1:0], addr[13:8]}  write data (W=1), else 0x00
 ui_in [7:0]   (ignored)     (ignored)               read data, sampled at the end of T3
 uio[1:0]      PH = 01       PH = 10                 PH = 11            (out)  bus phase
 uio[2]        W   (out)     write or OUT cycle, valid from T1
 uio[3]        HALTED (out)
 uio[4]        FAULT  (out)
 uio[5]        READY  (in)    tie high when unused
 uio[7:6]      reserved (out, 0)

 type: 00 instruction fetch   01 memory data read   10 memory data write   11 I/O  (W=0: IN, W=1: OUT)
 I/O cycles: addr[4:0] is the port number (IN: 0..7; OUT: the 5-bit field of F4), addr[13:5] = 0
```

*Design rule, inherited from ING04 section 5.2 rule 2:* **no bus output depends combinationally
on `ui_in`**; read data reaches only registered state (`IR`, the operand latch, the ALU `B` input
into a register). This is what lets the proof treat `ui_in` as a free input per cycle.

**This differs from ING01 section 3.4's sketch** in one respect that matters: ING01 put data on
the bidirectional pins and left no output for the phase. With the address multiplexed over all
eight outputs, an external latch cannot tell `T1` from `T2` without a phase pin, and 24 pins do
not leave room for a bidirectional data bus *and* a phase. Splitting read data (`ui_in`) from
write data (the `T3` slot of `uo_out`) frees `uio[1:0]` for the phase. Cost: three clocks per
bus cycle and an external address latch (two registers of 8 and 6 bits).

**Tiny Tapeout profile.** The pins above; one clock; `rst_n` asynchronous reset. Memory, ROM and
ports live on the demo board (an RP2040 or FPGA emulating the cut at a slow clock), the same
arrangement as ING04 P3. The tile count is an estimate (4.7) and **the tile size and pin counts
must be re-verified against current Tiny Tapeout documentation** before any commitment
(PF46 7.2); payment and submission are owner actions.

**FPGA profile.** The same netlist wrapped by (a) an address latch built from the phase pins,
(b) a 16 KiB block RAM initialised from the image, (c) 8 input and 24 output port registers, (d)
`READY` tied high. The wrapper is **outside** the "only our gates" claim and states so (ING01
section 3.4). The Ingot-8M microcontroller of ING01 section 5 later replaces (b) and (c) with
bricks.

### 4.4 Cycles per instruction

Clocks per instruction = 3 x (bus cycles), with `READY` high. **A function of the first byte
only**, so data-independent (ING01 section 3.5):

| Instruction class | Bus cycles (type, in order) | Clocks |
|---|---|---:|
| `MOV r,r`, ALU `r`, rotates, `INR/DCR r`, returns (taken or not), `HLT`, fault | IF | 3 |
| `MOV r,M`, ALU `M` | IF, MR | 6 |
| `MOV M,r` | IF, MW | 6 |
| `MVI r`, ALU immediate | IF, IF | 6 |
| `IN p`, `OUT p` | IF, I/O | 6 |
| `INR M`, `DCR M` | IF, MR, MW | 9 |
| `MVI M` | IF, IF, MW | 9 |
| `JMP`, `CAL`, `Jcc`, `Ccc` (taken or not) | IF, IF, IF | 9 |

Maximum 9, minimum 3. Three further rules: **(1)** a conditional jump, call or return spends the
same clocks taken or not taken (the condition only decides whether the program counter or the
stack changes at the end); **(2)** the program counter is advanced at the end of `T3` of a fetch
cycle **only if the fetched byte is accepted** (for byte 1, "defined and implemented", decided
combinationally from `ui_in` by the decoder); this is what makes the fault atomic (section 3.6);
**(3)** wait states only lengthen `T3`; every architectural flop holds while `READY = 0`.

### 4.5 Block diagram

```
                       +--------------------------- seq-fsm (phase T1..T3, cycle 0..2, halted, fault) --------+
                       |  inputs: decode lines (from IR), READY        outputs: enables and selects for all   |
                       +--------------------------------------------------------------------------------------+
     ui_in[7:0] ---> IR (8)  ---> decode-pla (generated from isa-table; 256 entries, F8/F9 irregular)
        |   \                          | control lines
        |    +--> operand latch (8) ---+--------------------------------+
        |                                                                v
        |        regfile 7x8 (2R1W) --A--> +----------+       +------------------+
        |           ^  ^  (brick)         | alu-slice |--8-->| result mux       |--> regfile write
        |           |  +--r--> B-select ->| x2 (new)  |      | (alu/rot/in/mov) |--> A
        |           |                     +----------+       +------------------+
        |           |                        | cy,z,s,p         ^ rotate-unit (new)
        |           |                        v                  |
        |           |                  flags-unit (new) ---> cond select ---> taken
        |           |                                                            |
        |   addr mux: PC (stack word 0) | H:L | port ---> bus-mux8 (new) ---> uo_out (T1/T2/T3 slots)
        |                                                      ^
        +--- pushdown-stack 8x14 (new)  word 0 = PC;  incrementer (ripple/incrementer brick) on word 0
```

### 4.6 Blocks, bricks, and estimates

*All cell and flop counts are **estimates** from the ING04 method (count the logic of each block,
price nothing yet); **Yosys `stat` decides** (slice I8-28).* "Reuse" means a builder exists today
in the crate named; "kit plan" means ING05 lists the brick but its claim is not on `main`; "new"
means no builder exists. Brick names are ING05's (sections 4.1, 4.4).

| Block of Ingot-8 | ING05 brick or chip-local | Status | Parameters | Est. cells | Est. flops |
|---|---|---|---|---:|---:|
| register file A..L, 2 read, 1 write | `regfile` (`hnl-bricks-mem`) | reuse; claim by ING05 B1b | `regs=7, width=8, read_ports=2, write_ports=1` | 160 | 56 |
| flags `CY Z S P` | register + `flags-unit` | `register` reuse; `flags-unit` **new** | width 4 | 40 | 4 |
| ALU: add, adc, sub, sbb, and, xor, or, cmp | 2 x `alu-slice` (4-bit, generate/propagate) over `ripple-adder`, `subtractor` | `alu-slice` **new** (extracted from Ingot-4's chip-local ALU, ING01 3.5); adders reuse | 2 slices | 190 | 0 |
| rotates | `rotate-unit` | **new** | width 8 | 45 | 0 |
| zero, sign, parity detect | `is_zero` (reuse) + parity tree inside `flags-unit` | partly new | width 8 | (in flags) | 0 |
| return stack and PC | `pushdown-stack` | **new** (Q6); the kit `stack` is the alternative | depth 8, width 14 | 310 | 115 |
| PC incrementer | `incrementer` | reuse; or `pc-counter` (ING05 B10) | width 14 | 30 | 0 |
| condition select | `mux_tree`, `equals_const` | reuse | 4:1 + sense | 12 | 0 |
| instruction decode | `decode-pla` from `isa-table` | **new**, generated | 256 entries, about 25 control lines | 200 | 0 |
| sequencer | `seq-fsm` | **new**, generated from a state table | 3 phases x 3 cycles | 80 | 6 |
| bus multiplexer | `bus-mux8` | **new** | 14-bit address, 2-bit type, W | 60 | 0 |
| operand paths: ALU `B` select, write-data mux, `IR` and operand latch | `mux_tree`, `register`, `input-sync` (for `READY`) | reuse | 8-bit | 130 | 18 |
| **Total (estimate)** | | | | **about 1,250** (range 1,100 to 1,650) | **about 200** |

**New bricks to be added to the ING05 catalogue.** `alu-slice`, `flags-unit`, `rotate-unit`,
`bus-mux8`, `seq-fsm`, `decode-pla`, `isa-table` are already named in ING05 4.4 / ING01 3.6
(ING05 holds them in one slice, B12, "XL: 3,500 across 3 PRs"); this spec **proposes splitting
B12 into five** (slices I8-12 to I8-16) and **adds one**, `pushdown-stack`. Kit bricks reused:
`regfile`, `register`, `incrementer`, `decrementer`, `ripple-adder`, `subtractor`, `equal`,
`is-zero`, `mux-tree`, `decoder`, `input-sync` (for `READY`), and the contracts `rom-cut` and
`sram-port` + `ram-model`.

### 4.7 Size and silicon (estimate, to be replaced by Yosys)

Method of ING04 section 8: `dfrtp_1` about 25 um2 plus an enable `mux2_1` about 11 um2 per state
bit; logic cells about 6 to 7 um2 on average; a 1x1 tile is on the order of 0.018 mm2 at half to two
thirds utilisation. About 200 flops give about 7,200 um2; about 1,250 cells give about 8,000
um2; **about 15,000 um2 of cell area, roughly 0.85 tile, so about 1.3 to 1.9 tiles placed: plan
for 2 tiles (1x2), range 1.5 to 3.** ING01 section 3.8 said "likely 3-5 tiles", from 230 flops
and "a 256-way decode"; the difference is the smaller flop count and a decode priced at about 200
cells. *Both are estimates.* **Re-verify the tile size and limits** against current Tiny Tapeout
documentation before committing (PF46 7.2). Shrinking options, if needed: none required by the
estimate; a stack-depth parameter (ING01 3.8) is **not** taken, because the oracles expose all
eight words.

---

## 5. The executable ISA model: `ingot8-isa`

A crate `code/packages/rust/ingot8-isa`, on `BvDomain` (`hw-proof::domain`), mirroring
`ingot4-isa` and `ingotg1-isa` module for module:

| Module | Content (as in `ingot4-isa`) |
|---|---|
| `step` | `Isa::step<D: BvDomain>`: **one definition of what an instruction does**, written once, read in two domains |
| `state` | `State<V>`: `regs[7]`, `flags[4]`, `stack[8]` (14-bit words), `depth` (3), `halted`, `fault`; generic over the value type |
| `opcodes` | an **independent** opcode table: length, mnemonic, class, bus-cycle count, implemented-or-not, for all 256 first bytes (the future `isa-table` data, slice I8-03) |
| `concrete` | scalar and bit-sliced evaluation (64 cases per call) for lock-step and exhaustive checks |
| `symbolic` | the same `step` as an AIG, for the miter, with an AND-count report |
| `oracle` | the model as a `cpu_lockstep::Oracle` |
| `defect` | deliberately broken rules, "the test of the test" (ING04 K1: 29 for Ingot-4) |
| `assembler` | a small assembler for the directed tests (the Rust 8008 assembler has the F5/F7 gaps; an Ingot-8 one is cheap and decouples tests from Route A) |

**The step signature** (a plan; the contract is `code/specs/ISA-ingot8-step-model.md`, slice
I8-03, written before any code, as `ISA-ingot4-step-model.md` was):

```
step(state, ext) -> (state', fx)

  ext = { b0, b1, b2 : the bytes at PC, PC+1, PC+2      (instruction fetch cycles)
          mval       : the byte at {H[5:0], L}           (the M read, MR cycle)
          pin        : the byte on the addressed input port }
  fx  = { cycles : 1, 2 or 3 bus cycles                   (the CPI function of section 4.4)
          mem_we, mem_addr(14), mem_wdata(8)               (MW cycle)
          io_we,  io_port(5),  io_wdata(8)                 (OUT)
          fault }
```

The model contains **no memory**: `ext` is what the bus returned, so the same function is the
specification side of the refinement (section 6.5) and, composed with `ram-model`, of the
composition proof (section 6.6).

**Differential oracles** (ING00 gate G4, independent means separately written): **`intel8008-simulator`**
(`Simulator::step` and `snapshot`) and **`intel8008-gatelevel`** (`GateLevelCpu::step` and
`snapshot`; present). The two share *types* but not logic (section 2), so the model is compared
with both. The comparison runs over **all 256 first bytes** with **state-randomised** operands
(registers, flags, stack words and depth, H:L, memory bytes, port values), the ING04 10.3.1
lesson (an exhaustive-over-opcode test missed a page-end case because the state was not
randomised): stack depth forced to 0, 6, 7; `PC` at `0x3FFC..0x3FFF`; `H` with bits 7:6 set.
Where the model differs from an oracle by design (`RST` and the 63 undefined bytes, F13 at
`0x3FFF`), the case is tagged and counted, not hidden.

Deliverables, as for Ingot-4: unit tests at 95% line and branch (ING00 G1); hostile-input
corpus (G2); `required_capabilities.json` empty, `#![forbid(unsafe_code)]` (G-sec).

---

## 6. Proof plan (VER18 terms)

Evidence words are `tested < bounded(N) < exhaustive < checked`. **Hardware stops at `checked`**
(ING00 section 3.1); this spec never claims more. Brick-level templates, sabotage sets and claims
belong to ING05; the table in 6.3 says what **this chip** needs from each and what it checks
itself.

### 6.1 The enumeration budget, stated exactly

From `hw-proof/src/limits.rs`: `MAX_ENUM_BITS = 30`, `MAX_ENUM_WORK = 2^30`. Work is
`(2^n / 64) x (AIG nodes)`, so the node budget at `n` input-plus-state bits is
**`nodes <= 2^(36 - n)`**: 65,536 at 20 bits, 4,096 at 24 (ING05 2.9 quotes "about 4,000"),
1,024 at 26, 64 at 30. `ingot4-proofs` runs `enum-bits 24` (ING05 2.9, section 8 item 6).

### 6.2 The epic's claim, checked

> "the last rung where every block can still be checked exhaustively at full width"

| Block | Input + state bits, full width | Node budget | Exhaustive? |
|---|---:|---:|---|
| ALU (`A` 8, `B` 8, op 3, carry-in 1) | 20 | 65,536 | **yes**, `domain: full` |
| rotate unit (`A` 8, `CY` 1, op 2) | 11 | huge | **yes** |
| flags unit (result 8, carry source, preserve) | about 12 | huge | **yes** |
| condition select (flags 4, `cc` 2, sense 1) | 7 | huge | **yes** |
| instruction decoder (`IR` 8) | 8 | huge | **yes, all 256 bytes** |
| 14-bit incrementer | 14 | huge | **yes** |
| sequencer (about 6 state + about 13 inputs) | about 19 | 131,072 | **probably yes** (to be confirmed by the real count) |
| bus multiplexer (addr 14, data 8, phase 2, type 2, W 1) | 27 | 512 | **no**: SAT; twin exhaustive |
| program counter with load (`pc-counter`, 14 state + 14 value + 2) | 30 | 64 | **no**: SAT; twin (width 4) exhaustive |
| register file 7 x 8, 2R1W (56 state + 3+3+3 addr + 8 data + 1) | about 74 | none | **no**: SAT; twin (2 x 2) exhaustive |
| push-down stack 8 x 14 (112 + 3 state, 14 data, 2 control) | about 131 | none | **no**: SAT with the invariants of 6.4; twin (depth 3, width 2) exhaustive |
| the whole core (about 200 state bits + inputs) | more than 200 | none | **no**: refinement by SAT (6.5) |

**Verdict.** The claim is **true for every combinational datapath and decode block** (ALU,
rotate, flags, condition, decoder, incrementer) and **false for every wide sequential block**:
the stack, register file, program counter at width 14 and the bus multiplexer. This is the same
split as Ingot-4 (ING05 2.9: "real instances by SAT, enumerable twins exhaustive"); what is new
is the *decoder* and *ALU* reaching a full exhaustive 20-bit domain, not that nothing needs SAT.
The epic's sentence should be read "every combinational block, at full operand width".

### 6.3 Obligations per block, with sabotage controls

Each row is one obligation of the VER18 kinds (`comb-equiv`, `step-equiv`, `reset`, `invariant`,
`refine`, `partition`). Every row carries a **control**: a deliberately broken netlist the same
claim must reject, and a counterexample replayed on the simulator (VER18 7). Per the lesson
*a sabotage control must break the property the claim actually checks*, each mutant below
changes the output the claim compares, not an operation that appears on both sides; and per
*a single-cell mutation sweep finds dead logic functional tests cannot* the sweep slice
(I8-26) retypes every cell of the chip-local blocks.

| Block | Claim | Method, rung | Sabotage control (must be rejected) |
|---|---|---|---|
| ALU | `comb-equiv` to the `BvDomain` ALU function on all `(op, a, b, cin)` | `enumerated`, `domain: full` (20 bits) **and** `sat-drat` agreeing; rung `exhaustive` + `checked` | borrow polarity flipped on `SUB`; `ADC` ignores carry-in; `CMP` writes `A`; `ANA` leaves carry set; one bit of the XOR path swapped; carry out of the high slice dropped |
| rotate unit | `comb-equiv` | `enumerated`, full (11 bits) | `RAL` and `RAR` swapped; rotate through `CY` forgotten in `RLC` |
| flags unit | `comb-equiv`: `Z`, `S`, `P` of the result; `CY` source select; `INR/DCR` preserve `CY`; rotates leave `Z/S/P` | `enumerated`, full | parity inverted; `S` taken from bit 6; `INR` updates `CY`; rotate updates `Z` |
| condition select | `comb-equiv` over `(flags, cc, sense)` | `enumerated`, full | `S` and `P` rows swapped; sense inverted for `cc = 3` |
| decoder (`decode-pla`) | `comb-equiv`: every control line and the bus-cycle count for **all 256 bytes** against the independent `opcodes` table of `ingot8-isa`; **plus** coverage: implemented / left-out / undefined partition the 256 bytes (the `partition` claim of VER18 11.2) | `enumerated`, full (8 bits); rung `exhaustive` | one table row wrong (a `MOV` slot aliased to `IN`, F8); a conditional-return alias dropped (F9); an undefined byte decoded as `NOP`; `0x7E` decoded as `MOV A,M` |
| sequencer | `step-equiv` to the state-table model: next phase, next cycle, enables | `enumerated` if the real bit count fits, else `sat-drat` | `T3` does not repeat on `READY = 0`; a fault does not freeze the phase; the 3-cycle instructions stop after 2 |
| bus multiplexer | `step-equiv` to the `bus-mux8` model: `uo_out` per phase and cycle type | `sat-drat`; twin (width 4) exhaustive | `T1` and `T2` slots swapped; `W` raised on a read; write data driven in `T1` |
| `pushdown-stack` | `step-equiv` to the rotating-stack model of F12 (push, pop, hold, load word 0); depth saturation | `sat-drat` under the invariants of 6.4; twin exhaustive | pop does not zero word 7; push does not shift word 7 out; depth increments past 7 |
| `regfile` | cited: the ING05 `regfile` brick claim at these parameters, else re-run | `brick-cite` row or `step-equiv` (`checked`) | write enable on a read; two registers aliased; register 6 (`M`) stored |
| PC incrementer | cited or `comb-equiv` | exhaustive (14 bits) | carry into bit 8 dropped |
| operand paths (write-data mux, `B` select) | `comb-equiv` per source | `enumerated`, full where the mux fits 24 bits, else `sat-drat` | wrong source selected for `MVI M` |

**The chip-local logic is checked by the chip; the bricks are cited.** Where the ING05
`conform` machinery is not yet available (it needs K3, section 9), the chip's own proof program
re-runs the claim and the citation is added when the brick claim lands (the Ingot-4
`gate/ingot4/regfile-*` precedent, ING05 B1b).

### 6.4 Reset and invariants

* **Reset (both forms of VER18 5.3).** From any state, one asserted reset clock reaches the
  documented state: every flop to 0 (`PC = 0`, stack words 0, depth 0, flags 0, registers 0,
  `HALTED = FAULT = 0`, phase `T1`, cycle 0). Control: a mutant whose `P` flop resets to 1
  (the oracles' reset leaves `P = 0`, F11), one whose stack word 7 is not reset, one whose depth
  is not reset. The 200-odd state bits are within `MAX_STATE_BITS = 1024`.
* **Invariants** (VER18 5.5, `induction(k)`; the base and the step are each a `sat-drat` row;
  these are the *plan*, to be confirmed or amended by the proof):
  1. `phase` is one of `T1, T2, T3` (not the fourth code), and `cycle index <= n(IR) - 1` where `n`
     is the bus-cycle count of the instruction in `IR`;
  2. `depth <= 7`;
  3. **`stack[i] = 0` for all `i > depth`** (the shift-and-zero structure of F12; inductive for
     push, pop and load);
  4. `FAULT` implies `HALTED`;
  5. `HALTED` freezes the program counter, the registers, the flags and the stack, and holds the
     bus idle (no write and no `W`);
  6. while `READY = 0` in `T3`, every architectural flop holds.

  Controls: a mutant that lets `depth` reach 8 (breaks 2), one whose pop forgets the zero-fill
  (breaks 3: 3 is the one the refinement actually needs), one that increments `PC` on a fault
  (breaks 4 and 5 and the atomic-fault claim).

### 6.5 Whole-CPU refinement

The VER18 5.6 form. **The ingredients:**

| Ingredient | Ingot-8 |
|---|---|
| `A`, `step_A` | `ingot8-isa::Isa::step` (section 5), `ext` as in section 5 |
| `Boundary(s)` | phase `T1` and cycle index 0 |
| `Inv(s)` | the conjunction of 6.4 |
| `abs(s)` | the identity on the 177 architectural bits (the `pushdown-stack` choice, Q6) |
| `ext(i_1..i_c)` | `b0` is `ui_in` at the end of `T3` of cycle 1, `b1` of cycle 2 (if any), and so on; `mval` and `pin` likewise from the `MR` and `I/O` cycles |
| `done_k` | `k = 3 x n(first byte)` (the CPI function of 4.4), computed **on the specification side** |
| `obs_k` | **mandatory** for every port the core drives to the cut: `uo_out` at `T1`, `T2` and `T3`, the type, `W`; the memory address of each bus cycle and the write data are what the proof compares |
| `Env` | **`READY = 1`** (see below) |
| `K` | **9** |

**Problem F16.** `K = 9` exceeds the engine's `MAX_REFINE_K = 8`. Options, in order of
preference: **(a)** raise the constant to 12 with a recorded decision (VER18 11.1: a budget is
raised by a specification change, "not a command-line flag") and measure the unrolled miter
(`max_refine_ands <= 2^22`; nine copies of a core of the size of 4.6 are an estimated tens of
thousands of AND nodes); **(b)** split by opcode class (VER18 11.2 `partition` with a coverage
obligation) with a per-class `K` of 3, 6 or 9, if the engine allows a per-case `K` (not checked
here); **(c)** shorten the longest instructions to 8 clocks (not possible with a three-clock
bus cycle). Default **(a)**; slice I8-21; it is an owner decision because VER18 treats budgets
as such (Q4).

**Wait states.** A refinement under unbounded `READY` patterns has no bound `K`. The plan: the
`refine` claim is made with `Env: READY = 1`, and a separate **`wait-stutter` claim**
(`step-equiv` + invariant 6) shows that a clock with `READY = 0` in `T3` changes no
architectural state and no bus output. The *composition* of the two into "any `READY` pattern" is
a stuttering argument that this repository **does not machine-check**; it is recorded as an
open item in the receipts and the README, not hidden.

**Controls** (mutation of the cone of the `Bad` expression, VER18 12.4.2): every single-gate edit
of the chip-local blocks is caught or shown equivalent; named controls: `MOV M,r` writes the old
`H:L`; a jump taken on the wrong flag polarity; the third fetch cycle dropped for `CAL`; the
return address pushed before the PC increment; `INR M` writes in the read cycle.

**Rung: `checked`** for each claim, at the parameters checked, assuming the TCB items of ING00
3.1 (open); never above.

### 6.6 Composition and the cut

The ING00 rung-2 point: with the memory **cut**, the refinement above proves nothing about any
program until the cut is closed. The **composition proof** (slice I8-25) takes the core plus the
brick models `ram-model` and `port-model` in place of the cut ports and shows that the pair
refines "ISA step composed with a memory-and-port machine" (the ING04 section 10.2 "first
composition proof", reused). Its assumptions are exactly the cited brick claims and the two
contract ids of 4.2. Rung `checked`, at the parameters checked.

### 6.7 Evidence ids (proposals, ING00 6.3 grammar)

`gate/ingot8/netlist/core` (`netlist-extraction`); `gate/ingot8/truth-table/{alu,rotate,flags,cond,decoder,incr}`
(`exhaustive-truth-table`); `gate/ingot8/drat/{alu,seq,bus,stack,regfile}` (`drat-certificate`);
`gate/ingot8/step-equivalence/core` (`one-step-miter`); `gate/ingot8/port-cut/{ram,rom,ports}`
(`port-cut-proof`); `gate/ingot8/step-differential/lockstep`; `gate/ingot8/structural/cpi`;
`gate/ingot8/reset/core` and `gate/ingot8/invariant/{stack,phase,halt,wait}` (the two **new kinds**
of ING00 6.3, `gate/*/reset/*` and `gate/*/invariant/*`); `gate/ingot8/protocol/bus` (ING01 3.7,
a third new kind, pattern `gate/*/protocol/*`). Brick rows use `gate/brick/<name>/<slug>/<obligation>`
(ING00 6.1 amendment). Assumption ids kept or proposed: `gate.model.is-netlist`,
`gate.primitives.correct`, `gate.sequential.ideal-dff`, `gate.isa-equivalence`,
`gate.clocking.bounded-cycles-per-instruction` (replaces
`gate.clocking.one-instruction-per-cycle`, false here, ING00 6.2), `gate.reset.all-state-flops-reset`,
`gate.memory.external-ram-contract`, `gate.memory.external-rom-combinational`, and for the bus
`gate.bus.read-data-sampled-end-of-t3` (**new**, proposed). The published contract id is
**`contract.ingot8-isa.step`** (VER29 shape, ING00 6.4); it stays open until a netlist is bound
to it by digest (#20812).

---

## 7. The golden corpus

**Where.** `code/specs/data/ingot8/golden/` (the Ingot-4 layout of ING00 4.4): for each program
`<name>.oct` (human-readable source), `<name>.hex` (the image, a committed *input* decoded and
re-encoded canonically by `intel-8008-packager`), `<name>.expect.json` (final state, steps, port
log, generated). Directed assembly tests are `U*.asm` with an Ingot-8 assembler (section 5). A
`gen` and a `check` binary in `code/programs/rust/ingot8-golden` (section 8); `check` fails on any
byte of drift and is what `BUILD` runs.

**How it runs: four ways, in lock-step.** The Ingot-8 netlist (HNL simulation with a bus
environment model); the `ingot8-isa` model; **`intel8008-simulator`**; **`intel8008-gatelevel`**.
Agreement is required after every instruction on the architectural state (the model and the
oracles directly; the netlist at instruction boundaries), on the final state, and on the port
log. The bus environment model (ROM and RAM array under the contract; port latches that reproduce
the oracles' F4/F10 behaviour) is the *same* object for the netlist and the model, so the
oracles are the only independent vote on the contract (the ING04 F4/C4 pattern).

| Program | Source idea | Covers (tag) | Notes |
|---|---|---|---|
| O1 `ports-echo` | OCT00 echo: read `in(0)`, write `out(p, v)` forever | `IN`, `OUT`, `JMP`, `loop` | uses only ports the oracles decode (O1 default) |
| O2 `count` | count 0 to 255, `out` each | `INR`-free counting through `ADD`/`ACI`, `CMP`, `JTZ`, wrap | OCT00 |
| O3 `checksum` | OCT00 8-byte XOR checksum | **`XRA`**, loop, `static` | exercises the F3 fix |
| O4 `arith-wrap` | `u8` add and subtract at every boundary (0, 1, 127, 128, 255) | `ADD SUB ADC SBB`, carry, borrow, `CPI` | |
| O5 `bitwise` | `&`, `\|`, `^`, `~` over a table of byte pairs | `ANA ORA XRA XRI`, flags | F3 regression, all four operators |
| O6 `compare` | `==`, `!=`, `<`, `>`, `<=`, `>=` | `CMP`, `JTC JTZ JFZ JFC` | |
| O7 `statics` | read-modify-write of several statics at `0x2000..` | `MOV M,A`, `ADD M`, `MVI H/L`, the memory cut | RAM contract exercised |
| O8 `calls-7` | a chain of 7 nested calls and returns | `CAL`, `RFC`/`RET`, stack depth | the deepest legal nesting (F17) |
| O9 `multibyte` | 16-bit add via `adc`, `carry()` | `ADC`, `ACI`, `SBB` | needs the I8-07 intrinsics |
| O10 `rotate-parity` | `rlc rrc ral rar`, `parity()` | rotates, `ORA A`, `JFP` | |
| O11 `nested-loops` | `while` inside `loop` with `break` | `JMP`, `JTZ`, flag use | |
| O12 `four-args` | a function with four parameters | register allocation, `MOV` | exercises the F6 pressure limit |

**Directed tests the compiler cannot produce** (hand assembly, `U*.asm`): every `INR`/`DCR`
operand including `M`; `MVI M`; all eight conditions for jumps, calls and returns, taken and not
taken; every ALU operation with every source including `M` and the immediate forms; `RET`
(`0x3F`) and all 15 aliases; both `HLT` encodings; all `IN` ports; the four `OUT` opcodes; **the
overflow of the stack by an 8th nested call and an underflow, pinned as `OBSERVED:` tests**
(ING00 9.5; F12); `H` with bits 7:6 set (F2-like, address wrap in `M`).

**A constrained-random instruction stream** (ING01 3.7) generated from the `isa-table`: only the
185 implemented opcodes, legal operands, bounded depth, a fixed seed, run through all four. **A
coverage report** lists, for the corpus plus directed tests plus the stream, which of the 185
first bytes each program reaches, and **fails if any of the 185 is unreached**. `RST`
and the 63 undefined bytes get **netlist-only fault tests** against the ISA model (the oracles
refuse them; the model and the netlist must fault atomically).

**Honesty about status.** The three-way, here four-way, run is rung **`tested`** (a finite set of
runs, ING00 3.1). Programs that touch an oracle-versus-silicon question are tagged, and the
harness reports `agree`, `oracle-disagreement` or `defined-unimplemented` rather than a bare
pass (ING04 section 3.2 precedent).

---

## 8. The Oct-to-8008 end-to-end driver

### 8.1 What it is

A **Rust** program, `code/programs/rust/ingot8-golden`, with three commands and one library path:

```
 ingot8-golden compile <prog.oct> -o <prog.hex>     Oct -> IIR -> Ingot-8 image (Route B only)
 ingot8-golden run     <prog.hex> [--steps N]        four-way lock-step, prints the verdict and the final state
 ingot8-golden gen | check [--dir DIR]               write / verify the committed corpus (ING00 4.4)
```

`compile` is a thin wrapper over `lang_aot::compile_file_to_intel8008_bin` (section 2), extended
(it already parses, type-checks and lowers Oct to IIR, then specialises and calls the backend).
**It depends on no Route A crate.** LANG106 freezes `compiler-ir` and every `ir-to-*` crate: a
new dependent fails the Phase 0 gate. That is why the measurement of section 3 (which does cross
Route A) is a one-off tool and the driver is a new path.

### 8.2 What it must do (the work, in order)

1. **8008 profile in `oct-iir-compiler`** (F1). `in`, `out(port, v)`, `adc`, `sbb`, `rlc`, `rrc`,
   `ral`, `rar`, `carry`, `parity` lower to IIR `call_builtin` nodes with 8008 names and the port
   as a compile-time constant (OCT02 sketched `in -> call_builtin "in_byte"`). The existing host
   behaviour (`out` is `print_i64`) stays the **default profile**; the 8008 profile is selected
   explicitly. Recursion and call nesting beyond 7 are refused with a precise error (F17).
2. **`intel8008-backend` grows** (F2, and ING03 H1, which owns the common part): `mov`, the ALU
   operations (including the **OR, XOR and NOT of F3**), compares, branches, calls and returns, a
   `u8` register allocator for the register pressure of F6, plus the Oct-specific lowering of the
   builtins above (`OUT` to a port the oracles decode; see F4 and Q1).
3. **Image layout** (F5): statics assigned from `0x2000` in declaration order, `H:L` loads for
   access, the static-initializer preamble OCT01 specifies, the `_start` stub, `HLT`, ROM
   `0x0000..0x1FFF` and RAM `0x2000..0x3FFF` zero-filled.
4. **Instruction choices per F7:** `RET` as the oracles' `0x3F` (not `RFC` by the carry trick),
   `HLT` as `0xFF`, `OR` as `ORA`, `XOR` as `XRA`, `NOT` as `XRI 0xFF`.

### 8.3 Where it lives

| Piece | Path |
|---|---|
| Oct 8008 profile | `code/packages/rust/oct-iir-compiler` (a profile argument; new `OctProfile`) |
| backend growth | `code/packages/rust/intel8008-backend` (ING03 H1 plus the Oct slice) |
| the AOT entry | `code/packages/rust/lang-aot` (`compile_file_to_intel8008_bin`) |
| the driver, corpus generator and checker | `code/programs/rust/ingot8-golden` |
| the corpus | `code/specs/data/ingot8/golden/` |

### 8.4 Acceptance

* **Route B only.** `cargo tree -i compiler-ir -p ingot8-golden` shows nothing; the LANG106 gate
  passes.
* **Every golden program compiles, fits** (image at most 16 KiB; ROM part at most 8 KiB; statics
  at most the RAM region) **and agrees** four ways (section 7), with `gen` and `check` byte-stable.
* **The subset gate.** A test re-runs the census of section 3 over Route B output for the corpus
  and the 92-program set and **fails if any emitted first byte is not among the 185 implemented
  opcodes** (so the compiler can never emit a byte the chip faults on).
* **Parity with Route A (LANG106 Phase 2 rule).** For each program of the census set that Route A
  compiles *correctly*, the Route B image reaches the same final registers, static memory and port
  log. Programs where Route A is wrong (F3, F4) are **expected-difference rows with an issue**,
  not failures.
* **F3 and F4 are regression tests:** `|`, `^`, `~` and `out` to every port the profile allows.
* **Hostile inputs:** an oversize source, a program larger than ROM, recursion, nesting 8 deep, a
  port outside the allowed set, 7 arguments: each a typed error, never a panic (ING00 G2).

---

## 9. Slice plan

One PR per slice, in dependency order. **Size:** S under a day, M a few days, L a week or more.
**Kind:** H = mechanical (a recipe and a mechanical acceptance test), D = design-heavy. All
slices are **Rust only**; none touches the frozen Python `hardware-vm` or `nibble4-netlist`. Slices
marked **[K]** need an ING05 K-slice, **[B]** an ING05 B-slice, first; the K and B ids are
those of ING05 section 7. At the time of writing ING05 records K1a and K1b as implemented and
`brick-kit` exists; **`brick-models`, `brick-proofs` (K3) and the sweep harness (K4) are not on
`main`**, so every brick-claim slice waits for them.

| # | Slice | Acceptance criteria | Size | Kind |
|---|---|---|---|---|
| I8-00 | **This spec** (ING07) + the ING01 pointer | merged; the owner has answered the owner-marked questions of section 10 or accepted the defaults | S | done |
| I8-01 | **Oracle ledger**: `OBSERVED:` tests pinning F4, F7 to F13 (both oracles side by side, in a test-only location) **plus a state-randomised differential fuzz** of `intel8008-simulator` against `intel8008-gatelevel` over all 256 first bytes (section 5) | every finding has a test that fails if either oracle changes; the fuzz is clean or finds new findings that are recorded | M | D |
| I8-02 | **Owner decisions** on the questions of section 10 marked Owner (the `OUT` surface Q1, name Q10, silicon budget Q8) | section 3.4 and 10 updated | S | D (owner input) |
| I8-03 | **`ISA-ingot8-step-model.md` and the `isa-table` data**: written step-model contract (state, `step` signature, fault rule, CPI function, `0x3FFF` rule) and the 256-row table, checked against **both oracles'** classification and the assembler | table and both oracles agree on length and implemented-ness of all 256 bytes; reviewed before any I8-04 code | M | D |
| I8-04 | **`ingot8-isa`**: `step` on `BvDomain`, concrete and symbolic, independent `opcodes`, `defect` set, Ingot-8 assembler | unit tests at 95%+; differential fuzz against both oracles clean except the tagged rows; AND count reported; every `defect` caught | L | D |
| I8-05 | **`cpu-lockstep` made chip-generic** (F14): a state type for 8-bit chips (7 registers, stack words, depth, flags, memory digest, port log), old Ingot-4 tuples unchanged. **Shared crate: serialise against other chips** | Ingot-4 and Ingot-G1 lock-step results byte-identical; a planted aliased-RAM bug is caught at its first read-back | M | D |
| I8-06 | **Pointer: ING03 H0 and H1.** The 8008 backend growing `mov`, arithmetic, compare, branch, call (ING03 owns the common ops) | ING03 H1 acceptance met | (ING03) | D |
| I8-07 | **Oct 8008 profile** in `oct-iir-compiler` (8.2 item 1): intrinsics to IIR builtins, recursion and depth refusals, host profile unchanged | every intrinsic lowers; host `out` still `print_i64`; `lang-aot` test updated (the F1 test now covers both profiles) | M | D |
| I8-08 | **Oct lowering in `intel8008-backend`** (8.2 items 2 to 4): builtins, `ORA`/`XRA`/`XRI`, `RET`/`HLT` choices, **static layout and preamble**, image assembly; depends on I8-06, I8-07 and the Q1 decision | the 92-program census set compiles through Route B; F3 and F4 regression tests green; subset gate (8.4) passes | L | D |
| I8-09 | **`ingot8-golden`** program: `compile`, `run`, `gen`, `check` (8.1), four-way runner over the model and the two oracles (the netlist column is added by I8-20) | corpus runs three-way (model + two oracles); `check` fails on drift; no Route A crate in `cargo tree` | M | D |
| I8-10 | **Golden corpus** O1 to O12 and the directed `U*.asm` tests, with the coverage report | every one of the 185 implemented first bytes is reached; hostile corpus rejections typed | M | H |
| I8-11 | **Census as a test** (section 3 re-run over Route B in `lang-aot`) | the opcode set is asserted equal to or a subset of the 185; the Appendix A numbers are reproduced on Route A while it exists | S | H |
| I8-12 | **Brick: `alu-slice` and `flags-unit`** (ING05 B12, first of five) **[K3, K4; B1a]** | brick claims per ING05 2: the 20-bit ALU `domain: full`, the flags unit full; five sabotages each rejected; twin | L | D |
| I8-13 | **Brick: `rotate-unit`** and the condition select **[K3, K4]** | exhaustive, controls rejected | S | H |
| I8-14 | **Brick: `isa-table` and `decode-pla`** (generated from the I8-03 data) **[K3, K4; I8-03]** | decoder equals the independent table on all 256 bytes; the partition claim; module name carries the table digest (ING05 2.3) | M | D |
| I8-15 | **Brick: `seq-fsm` and `bus-mux8`** (the interface brick with its protocol contract) **[K3, K4]** | `step-equiv`; the protocol monitor of ING05 4.3 style accepts a reference master and rejects the planted slave | L | D |
| I8-16 | **Brick: `pushdown-stack`** (Q6) **[K3, K4; B1b]** | refines the rotating-stack model of F12; the invariant `stack[i]=0 for i>depth` | M | D |
| I8-17 | **`ingot8-netlist` blocks**: ALU, regs, stack and PC, decode, sequencer, bus, each built with `hnl-builder` and the existing `hnl-bricks-*` builders (cited by brick claims when I8-12 to I8-16 land) | each block equals `ingot8-isa` on random states (64 per call) | L | D |
| I8-18 | **`ingot8-netlist` top and `TopCpu`**: the blocks wired, a bus environment model (ROM/RAM array under the contract, port latches), a simulation that runs a hand-assembled program | `U*.asm` programs agree with the model; reset check | L | D |
| I8-19 | **`ingot8-oracles`**: the netlist as a `cpu_lockstep::Oracle`, stimulus, mutants **[I8-05]** | netlist agrees with the model on the stream; the mutant set is caught within the first affected instruction | M | D |
| I8-20 | **Four-way lock-step** of the full corpus and the random stream | O1 to O12, `U*`, and the stream agree four ways; `defined-unimplemented` and tagged rows reported | M | H |
| I8-21 | **Engine: the refinement bound** (F16, Q4): raise `MAX_REFINE_K` (or per-case `K`) with a VER18 amendment and a measurement | the amendment is merged; Ingot-4's refinement still passes unchanged | M | D |
| I8-22 | **`ingot8-proofs`, blocks**: the 6.3 table, citing brick claims, with controls and receipts | `gen` and `check` byte-stable; every control SAT with replay | L | D |
| I8-23 | **Reset and invariants** (6.4), including `stack[i]=0` | UNSAT with accepted certificates; all controls SAT | M | D |
| I8-24 | **Whole-CPU refinement** (6.5) with `READY = 1` and the `wait-stutter` claim **[I8-21]** | `checked` with the mutation sweep of VER18 12.4.2; the stuttering gap recorded in the README | L | D |
| I8-25 | **Composition proof** with `ram-model` and `port-model` (6.6) **[B3 (`ram-flops`, `sram-port`, `ram-model`)]** | `checked` at the parameters checked; assumptions exactly the cited claims and the contract ids | L | D |
| I8-26 | **Mutation sweep** over every chip-local block (the lesson: single-cell sweep finds dead logic) **[K4]** | each mutant caught or shown equivalent under `Env`/`Inv` | M | H |
| I8-27 | **Warrant `ingot8-isa` machine and `contract.ingot8-isa.step`** (VER29) **[#20810 to #20813]** | the Warrant machine and the Rust model equal by one miter; the contract published; or **recorded pending** | L | D |
| I8-28 | **Verilog, Verilator lint, Yosys `stat` spike** (`hnl-verilog`) | the real cells and flops replace section 4.7; the tile fit is recorded | M | H |
| I8-29 | **FPGA profile**: the block-RAM wrapper and port registers (4.3) | the golden corpus runs on the wrapper in simulation | M | H |
| I8-30 | **Tiny Tapeout package** `tt_um_ingot8` (needs #21022 and the Q10 name clearance) | passes the template lint, test and harden CI; **submission and payment remain owner actions** | M | H |

**Dependencies.** Two tracks start at once and need no kit: the **oracle and model track**
(I8-01, I8-03, I8-04, then I8-05) and the **Oct driver track** (I8-06 is ING03's H0/H1; I8-07
runs in parallel with it; I8-08 needs both and the Q1 decision; I8-09 and I8-10 follow). The
**brick track** (I8-12 to I8-16) waits for ING05 K3 and K4 and for B1a/B1b where marked, and
I8-14 also for I8-03; the five bricks are independent of one another, so two can be in CI at a
time (ING05 7.3 pacing). The **chip track** I8-17 needs I8-04 (the model to compare with) and
may build with the existing builders before the bricks land; I8-18 needs I8-17; I8-19 needs I8-18
and I8-05; I8-20 needs I8-19, I8-10 and I8-09. The **proof track** needs the netlist and the
bricks: I8-22 needs I8-17 and I8-12 to I8-16 (or re-runs the claims itself), I8-23 needs I8-22,
**I8-24 needs I8-23 and I8-21**, I8-25 needs I8-24 and ING05 B3, I8-26 needs I8-24 and K4, I8-27
needs #20811 to #20813 and I8-24. The **hardware path** I8-28 needs I8-18, I8-29 needs I8-28,
I8-30 needs I8-28 and #21022. The collision points are the shared kit and tool crates
(`hnl-builder`, `hw-proof`, `cpu-lockstep`, the brick-claim format): I8-05 and I8-21 touch them,
so **serialise those two against other chips' slices**; chip crates are free. Quality gates of
ING00 section 9 apply to every slice; a gate not met is recorded **pending**, never skipped.
Every slice carries literate headers, a README, a changelog shard, `/security-review` before
the push and `/babysit-pr` after (CLAUDE.md).

---

## 10. Open questions, with recorded defaults

"Owner?" marks the ones that genuinely need the owner (money, hardware, names, a spec budget).
None has been answered yet; the **recorded default** is what this spec assumes until it is.

| # | Question | Recorded default | Owner? | Owner decision |
|---|---|---|---|---|
| **Q1** | **Oct's `out` ports (F4).** The oracles' encoding reaches only ports 17 and 21; OCT00 documents 0 to 23 and the assembler encodes the rest as other instructions. | **Follow the oracles.** The Ingot-8 profile accepts `out(PORT, ..)` for `PORT` in `{17, 21}` only and refuses others at compile time with a precise error; the `IN` side keeps 0 to 7. No oracle is edited. | **Owner** (it narrows Oct's documented I/O surface; the alternative is an owner-approved correction of the oracles to the historical `OUT` encoding, a much larger change) | pending |
| **Q2** | Ingot-8's subset: 185 of 193 defined bytes, `RST` left out? | Yes (3.6). | no | |
| **Q3** | Behaviour on an unimplemented byte. | Atomic fault with a visible `FAULT` flop and pin (3.6); not `NOP`, not `HLT`. | no | |
| **Q4** | **Refinement bound (F16).** `K = 9` needs `MAX_REFINE_K` above 8. | Raise the constant to 12 with a VER18 amendment and a measurement (slice I8-21); per-class `K` as the fallback. | **Owner** (a proof budget is raised only by a recorded specification decision, VER18 11.1) | pending |
| **Q5** | Bus: three-clock cycle, split read and write data, phase on `uio` (4.3). | As 4.3. | no | |
| **Q6** | Stack: literal push-down shift register (`pushdown-stack`) or the kit `stack` ring plus a `PC` register. | The shift register: identity abstraction, bit-exact with the oracles (F12). | no | |
| **Q7** | Which `HLT` and `RET` bytes does the compiler emit. | `HLT = 0xFF` (the assembler's; both oracles accept `0x76` too) and `RET = 0x3F` (the oracles' own); the chip implements all of them. | no | |
| **Q8** | Memory and silicon: everything external (default) or a 128-byte on-die RAM window. | **All external**; the on-die window is Ingot-8M. Tile count estimated at 2 (range 1.5 to 3), to be replaced by the Yosys figure (I8-28). | **Owner** (it costs money: tiles and a shuttle) | pending |
| **Q9** | An instruction crossing `0x3FFF` (F13). | The netlist and model wrap; corpus excluded; recorded as `OBSERVED:`. | no | |
| **Q10** | **Name and trademark** of "Ingot-8" and the `tt_um_ingot8` metadata. | Cleared **before I8-30**; no public page or `info.yaml` uses the name before that (ING00 section 1 item 4). | **Owner** | pending |
| **Q11** | **Demo board and memory device.** The Tiny Tapeout profile assumes a board that emulates the cut (an RP2040 or FPGA). | The ING04 P3 arrangement; the owner names the board and owns the pin wiring. | **Owner** (hardware) | pending |
| **Q12** | Should the first Oct corpus be extended beyond the 93 unit-test programs before the subset is frozen? | Freeze on the 185-opcode set (it already covers the measured set and every regular instruction); add programs by the same gate (the subset gate of 8.4 fails if the compiler ever emits an unimplemented byte). | no | |
| **Q13** | Split ING05 B12 into the five slices I8-12 to I8-16 and add `pushdown-stack`. | Yes; this is a proposed amendment to ING05 section 7.2 and its catalogue (4.4), to be made by the ING05 owner. | no (coordination) | |
| **Q14** | Spec number: ING07, because ING04 and ING05 reserve ING06 for the Level 2 bus spec. | ING07. | no | |

---

## 11. Non-goals

* No claim above `checked`; no `proved`. Hardware is `checked` at best (ING00 3.1).
* No equivalence with the historical part, no timing, no electrical or pinout claim.
* No interrupts, no `RST`, no DMA, no self-modifying-code guarantee beyond the memory contract.
* No on-die memory in the default profile (Q8); no UART, timer or GPIO (Ingot-8M, ING01 section 5).
* No change to `intel8008-simulator` or `intel8008-gatelevel` as part of the netlist work; any
  correction is a separate, owner-approved PR (ING00 section 8).
* No use of the Python `hardware-vm`, `nibble4-netlist` or any new dependent of `compiler-ir`.
* No Tiny Tapeout submission, payment or trademark clearance (owner actions).

---

## Appendix A. Reproducing the measurement

Run from a throwaway directory **outside the repository**; nothing here is committed. Paths below
use `$REPO` for the repository root.

**1. Extract the Oct sources** (`extract.py`; run with `python3 -I extract.py <out-dir>` from
`$REPO/code/packages/python`):

```python
import ast, sys, os, glob
out = sys.argv[1]
srcs = {}
for f in glob.glob('oct-ir-compiler/tests/*.py'):
    t = ast.parse(open(f).read())
    for n in ast.walk(t):
        if isinstance(n, ast.Constant) and isinstance(n.value, str) and 'fn main' in n.value:
            srcs[n.value] = f
for i, s in enumerate(srcs):
    open(os.path.join(out, f"p{i:03d}.oct"), "w").write(s)
print(len(srcs), "distinct sources")        # 93
```

**2. Oct to compiler-IR text** (Python, Route A; `py2ir.py`; run from your scratch directory with
`PYTHONPATH` set to the `src` directories listed in
`$REPO/code/packages/python/oct-ir-compiler/BUILD`, ending with `compiler-ir/src` and
`oct-ir-compiler/src`):

```python
import sys, glob, os
from oct_parser import parse_oct
from oct_type_checker import check_oct
from oct_ir_compiler import compile_oct, INTEL_8008_IO
from compiler_ir import print_ir
ok = bad = 0
for f in sorted(glob.glob(sys.argv[1] + "/*.oct")):
    try:
        r = check_oct(parse_oct(open(f).read()))
        assert r.ok
        open(f[:-4] + ".ir", "w").write(print_ir(compile_oct(r.typed_ast, INTEL_8008_IO).program))
        ok += 1
    except Exception as e:
        print("ERR", os.path.basename(f), type(e).__name__); bad += 1
print("compiled", ok, "failed", bad)           # compiled 93 failed 0
```

**3. The Rust census tool** (`Cargo.toml` with its own empty `[workspace]`; path dependencies on
`compiler-ir`, `ir-to-intel-8008-compiler`, `intel-8008-assembler`,
`coding-adventures-intel8008-simulator` under `$REPO/code/packages/rust`). Build with
`unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS JDK_JAVA_OPTIONS`, a private `CARGO_TARGET_DIR`,
`RUSTUP_TOOLCHAIN=1.100`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`; run
`cargo run --offline -q -- <dir of .ir files>`. Source (`src/main.rs`):

```rust
// ing8-measure: IR text -> Rust codegen -> Rust assembler -> bytes; static sweep + dynamic run.
use coding_adventures_intel8008_simulator::Simulator;
use std::collections::BTreeMap;

// Copy of the simulator's private `instruction_length` (intel8008-simulator/src/lib.rs).
fn len_of(op: u8) -> Option<usize> {
    let (group, ddd, sss) = (op >> 6, (op >> 3) & 7, op & 7);
    match group {
        0 if sss == 4 => None,
        0 if sss == 6 => Some(2),
        0 => Some(1),
        1 if op == 0x7C || op == 0x7E => Some(3),
        1 if ddd <= 3 && matches!(sss, 0 | 2 | 4 | 6) => Some(3),
        1 | 2 => Some(1),
        3 if op == 0xFF => Some(1),
        3 if sss == 4 => Some(2),
        _ => None,
    }
}

// Mnemonic family of an opcode byte, asked of the simulator itself (one step on [op,0,0,0]).
fn family(op: u8) -> String {
    match Simulator::new().run(&[op, 0, 0, 0], 1) {
        Ok(t) => t[0].mnemonic.split_whitespace().next().unwrap().to_string(),
        Err(_) => "UNDEF".into(),
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("usage: ing8-measure <dir of .ir files>");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "ir")).collect();
    files.sort();
    let (mut ok, mut rejected, mut asm_fail, mut sweep_bad) = (0, 0, 0, 0);
    let (mut stat, mut progs, mut dynamic) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut asm_mn: BTreeMap<String, usize> = BTreeMap::new();
    let (mut total, mut biggest) = (0usize, 0usize);
    let (mut halted, mut limit, mut run_err) = (0, 0, 0);
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let prog = compiler_ir::parse_ir(&std::fs::read_to_string(f).unwrap()).expect("IR parse");
        let mut asm = match ir_to_intel_8008_compiler::IrToIntel8008Compiler.compile(&prog) {
            Ok(a) => a,
            Err(e) => { rejected += 1; println!("CODEGEN_REJECT {name} {:?}", e.iter().map(|x| x.rule).collect::<Vec<_>>()); continue }
        };
        for l in asm.lines().filter(|l| l.contains("unsupported opcode")) { println!("UNSUPPORTED {name}: {}", l.trim()); }
        // The Rust assembler resolves code labels only: give each static a RAM address from 0x2000.
        let mut addr = 0x2000usize;
        for d in &prog.data {
            asm = asm.replace(&format!("hi({})", d.label), &((addr >> 8) & 0x3F).to_string())
                     .replace(&format!("lo({})", d.label), &(addr & 0xFF).to_string());
            addr += d.size;
        }
        for l in asm.lines() {
            let t = l.trim();
            if t.is_empty() || t.ends_with(':') || t.starts_with(';') || t.starts_with("ORG") { continue }
            *asm_mn.entry(t.split_whitespace().next().unwrap().to_string()).or_default() += 1;
            if t.starts_with("OUT") || t.starts_with("IN ") {
                *asm_mn.entry(format!("[{}]", t.split_whitespace().collect::<Vec<_>>().join(" "))).or_default() += 1;
            }
        }
        let bytes = match intel_8008_assembler::assemble(&asm) {
            Ok(b) => b,
            Err(e) => { asm_fail += 1; println!("ASM_FAIL {name} {}", e.0); continue }
        };
        ok += 1; total += bytes.len(); biggest = biggest.max(bytes.len());
        let (mut i, mut seen) = (0, std::collections::BTreeSet::new());
        while i < bytes.len() {
            match len_of(bytes[i]) {
                Some(l) => { *stat.entry(bytes[i]).or_insert(0usize) += 1; seen.insert(bytes[i]); i += l }
                None => { sweep_bad += 1; i += 1 }
            }
        }
        for b in seen { *progs.entry(b).or_insert(0usize) += 1; }
        for stim in [0u8, 0x5A] {                       // two input-port stimuli
            let mut s = Simulator::new();
            for p in 0..8 { s.set_input_port(p, stim).unwrap(); }
            match s.run(&bytes, 200_000) {
                Ok(tr) => {
                    if s.halted() { halted += 1 } else { limit += 1 }
                    for t in &tr {
                        *dynamic.entry(t.raw[0]).or_insert(0usize) += 1;
                        assert_eq!(len_of(t.raw[0]), Some(t.raw.len()), "length rule disagrees with simulator");
                    }
                }
                Err(e) => { run_err += 1; println!("RUN_ERR {name} stim {stim:#x}: {e}") }
            }
        }
    }
    println!("files {} ok {ok} codegen-rejected {rejected} asm-fail {asm_fail} sweep-bad {sweep_bad}", files.len());
    println!("image bytes total {total} max {biggest}");
    println!("runs halted {halted} step-limit {limit} err {run_err}");
    println!("--- assembler mnemonics (static) ---");
    for (m, c) in &asm_mn { println!("{m:8} {c}"); }
    println!("--- opcode bytes: family, static count, programs, dynamic count ---");
    for (b, c) in &stat {
        println!("{b:#04x} {:5} static {c:5} progs {:3} dyn {:8}", family(*b), progs[b], dynamic.get(b).copied().unwrap_or(0));
    }
    println!("distinct opcode bytes: static {} dynamic {}", stat.len(), dynamic.len());
    let defined = (0..=255u8).filter(|b| len_of(*b).is_some()).count();
    println!("defined first bytes per the simulator length rule: {defined}");
    let mut fam: BTreeMap<(String, usize), usize> = BTreeMap::new();
    for b in 0..=255u8 { if let Some(l) = len_of(b) { *fam.entry((family(b), l)).or_default() += 1; } }
    for ((f, l), c) in &fam { println!("FAM {f:5} len {l} opcodes {c}"); }
    let undef: Vec<String> = (0..=255u8).filter(|b| len_of(*b).is_none()).map(|b| format!("{b:02x}")).collect();
    println!("undefined ({}): {}", undef.len(), undef.join(" "));
}
```

**Output on `bf86f8585f9`** (abridged to the lines quoted in section 3):

```text
UNSUPPORTED p023: ; unsupported opcode: OR
UNSUPPORTED p024: ; unsupported opcode: XOR
UNSUPPORTED p025: ; unsupported opcode: NOT
UNSUPPORTED p076: ; unsupported opcode: XOR
CODEGEN_REJECT p079 ["register_count", "register_count", ...]
files 93 ok 92 codegen-rejected 1 asm-fail 0 sweep-bad 0
image bytes total 2577 max 108
runs halted 178 step-limit 6 err 0
distinct opcode bytes: static 47 dynamic 47
defined first bytes per the simulator length rule: 193
undefined (63): 04 0c 14 1c 24 2c 34 3c c0 c1 c2 c3 c5 c6 c7 c8 c9 ca cb cd ce cf d0 d1 d2 d3 d5 d6 d7 d8 d9 da db dd de df e0 e1 e2 e3 e5 e6 e7 e8 e9 ea eb ed ee ef f0 f1 f2 f3 f5 f6 f7 f8 f9 fa fb fd fe
```

Without the data-label substitution in the tool, 7 programs fail to assemble (`Undefined label
in "hi(X)"`), which is finding F5. The tool is the "one-off" the plan calls for; slice I8-11
replaces it with a test over Route B output.

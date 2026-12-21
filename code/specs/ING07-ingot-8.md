# ING07 - Ingot-8: an 8008-compatible core that runs Oct, built from bricks and checked

**Status:** Revision 2; the owner accepted every recorded default of section 10 on 2026-12-17. Specification only: no implementation code, no
new crates. Every cell, flop and area figure is an **estimate** and is labelled so; every proof
row is a **plan**. Nothing here is claimed `tested`, `exhaustive` or `checked` yet.
**Issue:** adhithyan15/coding-adventures#20815, "Ingot-8: 8008 subset running Oct" (milestone M6
of epic #20816).
**Spec number.** ING04 and ING05 already reserve the name "ING06" in text for the Level 2 bus
adapter (`nibble-bus-adapter`), and no ING06 file exists, so this spec takes the next free number,
**ING07**. ING01 section 3 says the chip spec would be "`PF47-ingot-8-cpu.md`, or the next free PF
number"; that sentence now points here. Rename if the owner prefers.
**Parents:** [ING00](ING00-ingot-cpu-family.md) (family, chip contract, guarantee chain, quality
gates), [ING01](ING01-ingot-scaling-roadmap.md) section 3 (Ingot-8 in detail; this is the spec ING01
promised), [ING05](ING05-ingot-brick-kit-v1.md) (the brick kit, which owns every brick slice),
[VER18](VER18-hardware-proofs.md) (proof obligations).
**Precedents followed:** [ING04](ING04-ingot-4x.md) (structure and depth of a chip spec; its section
13.2 is the model for pointing at ING05), [GPU00](GPU00-ingot-g1.md) (slice-plan format),
[ING03](ING03-nib-on-historical-backends.md) (the 8008 backend slices H0 and H1, shared with
Ingot-8), [OCT00](OCT00-oct-language.md), [OCT01](OCT01-intel-8008-backend.md),
[OCT02](OCT02-oct-rust-frontend.md) and [LANG106](LANG106-retire-compiler-ir-route.md).
**Verified against:** `origin/main` at `bf86f8585f9` (2026-12-17), by reading the sources named below
and by running the measurement of section 3 (reproducible from Appendix A).
**Tracking:** GitHub issues, not this file. Related issues filed during review: #21760 (`OUT` port
encoding), #21761 (encoder `RET = 0x07` is `RTC`; assembler `RET` aliases `RFC`), #21762 (the Rust
back half turns unsupported ops into comments; README register-map nit), #21763 (no statics data
layout).

---

## 0. The one-paragraph version

Ingot-8 is the second rung of the Ingot ladder: an 8-bit CPU that executes **every instruction
the two Rust oracles define (193 of the 256 first bytes; the other 63 fault)**, with its
**memory and I/O outside the netlist** behind a multiplexed bus and a stated memory contract. The
scope is *measured*: of those 193 first bytes the Oct compiler emits **51 distinct opcode bytes
(26 mnemonics)** over the 92 programs that compile; the rest are decoded because the oracles define
them and the decoder is a table, so leaving a row out saves nothing and costs a special case (tier
table, section 3.6). It is built from kit bricks wherever ING05 has them and from a handful of new
bricks where it does not. It is checked the way Ingot-4 is (VER18): blocks exhaustively or by SAT
with sabotage controls, a reset proof, inductive invariants, and a whole-CPU refinement against an
executable ISA model, `ingot8-isa`, with the memory as a cut port. Oct programs run four ways in
lock-step: the netlist, the ISA model, and the two Rust reference simulators, each compared with
the program's **source-level expected result**. The headline results of this revision are:

1. **No Rust route compiles real Oct to the 8008 today.** The Rust route (`oct-iir-compiler` to
   `intel8008-backend`) rejects every 8008 intrinsic but `out` and its back end emits `const` and
   `ret` only. The route that does compile Oct is the **all-Python Route A** (`oct-ir-compiler` to
   `ir-to-intel-8008-compiler` to `intel-8008-assembler`), which LANG106 retires. It compiles
   Oct's `|`, `^` and `~` correctly, but **encodes `out(port, v)` as an instruction that executes
   as something else for every port the Oct documentation lists** (finding F4), **cannot assemble
   a program that uses a static** (F5), and **overwrites `H`/`L` that it also uses as variables**
   (F18, newly found by running it). The driver of section 8 is therefore real compiler work.
2. **The rest of the hardware proof plan has two engine-shaped holes.** The epic's claim that this
   is "the last rung where every block can still be checked exhaustively at full width" is true
   only for combinational blocks with at most about 24 to 26 input bits; the stack, register file
   and the whole core need SAT (section 6.2). And a 9-clock instruction exceeds the engine's
   `MAX_REFINE_K = 8` (section 6.5).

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
        ROM + RAM + 8 input ports + 24 output ports  = a "cut" (contract, no rung)   (section 4.2)

   checked against:  ingot8-isa (BvDomain)  <-- differential -->  intel8008-simulator, intel8008-gatelevel
```

---

## 1. Name, licence, and what "8008-compatible" means here

1. **Name.** The product is **Ingot-8**. The words "Intel", "8008" and the vendor's other marks
   are never a product name, a crate name of ours, or `info.yaml` content (ING00 section 1). This
   file says "8008-compatible" for the instruction set and refers to the existing crates
   (`intel8008-simulator` and the rest) by their paths because those are their names. Licence:
   **MIT**, for every crate, program and the Tiny Tapeout package (ING00 section 1 item 5). A
   trademark search on "Ingot" is still an **owner action** (ING00 section 1 item 4).
2. **What defines "compatible".** As in ING04 section 1, the definition is operational: **the two
   Rust oracles are our definition of the instruction set**, `intel8008-simulator` (behavioural,
   spec 07f) and `intel8008-gatelevel` (07f2). Ingot-8 does what the oracles do on every defined
   instruction, under the profile of section 3.5. Where the oracles disagree with each other, with
   the assembler, or with Oct's documentation, that is a *finding* (section 3.4), resolved by an
   owner decision, never by editing an oracle inside a netlist PR (ING00 section 8).
3. **Silicon is not claimed.** The encoding the oracles implement is **not** verified here to
   equal the encoding of the historical part: it is an 8080-style layout (`MOV` in group `01`,
   `HLT` at `0x76` and `0xFF`, `IN` at `01 PPP 001`; finding F8). The repository contains no copy of
   the historical data sheet. "Compatible" therefore means "compatible with the repository's
   oracles", and the README and tape-out text must say so. No electrical, timing or pinout
   equivalence is claimed.
4. **Rust only.** Everything this spec proposes is Rust. The Python `hardware-vm` HNL simulator
   and `nibble4-netlist` are a frozen earlier lane and are not used. Python appears in one place:
   the **measurement** of section 3 runs the existing Python Route A (the only route that compiles
   Oct today) as a scratch tool; no slice depends on it.

---

## 2. What exists today (inventory, by path)

Everything in this table was read, not recalled. "Not present" means a search of the tree found
nothing.

| Item | Path | What it is, as read |
|---|---|---|
| Behavioural oracle | `code/packages/rust/intel8008-simulator/src/lib.rs` | `Simulator::{load_program, step, run, snapshot, reset}`; `Trace` (address, raw bytes, mnemonic, `a_before/after`, flags, memory address and value); `Intel8008State` (registers[8], 16 KiB memory, `stack[8]`, `stack_depth`, flags, halted, 8 input and 24 output port latches); `Intel8008Error::{UnknownOpcode, TruncatedInstruction, Halted, ProgramOutOfRange, ...}`. Every failure is detected before state changes (spec 07f). |
| Gate-level oracle | `code/packages/rust/intel8008-gatelevel/src/{cpu,decoder,alu,registers,pc,stack,state,bits}.rs` | `GateLevelCpu` with the same public API. `FLIP_FLOP_COUNT = 131_504`. **It depends on the simulator crate for its types** (`Flags`, `Trace`, `Intel8008Error`, `Intel8008State`), so the two oracles share types but not logic. |
| Oracle conformance | `.../intel8008-simulator/tests/completion_contract.rs`, `.../intel8008-gatelevel/tests/completion_contract.rs` | All 256 first bytes classified; fetch widths checked; gate-level compared with the functional oracle. |
| **Route A, all Python** | `code/packages/python/{oct-lexer,oct-parser,oct-type-checker,oct-ir-compiler,compiler-ir,ir-to-intel-8008-compiler,intel-8008-ir-validator,intel-8008-assembler,intel8008-simulator,intel8008-gatelevel,intel-8008-packager}` | The complete, working Oct-to-8008-image path: `oct_ir_compiler.compile_oct(typed_ast, INTEL_8008_IO)` gives an `IrProgram`; `IrToIntel8008Compiler().compile` validates then emits assembly (`codegen.py` handles `OR`, `XOR`, `NOT` at lines 327 to 331: `ORA r`, `XRA r`, `XRI 0xFF`); `intel_8008_assembler.assemble` gives bytes. Frozen by LANG106 (no new dependents; slated for deletion). |
| Route A back half, Rust port | `code/packages/rust/ir-to-intel-8008-compiler/src/{lib,codegen}.rs`, `code/packages/rust/intel-8008-ir-validator`, `code/packages/rust/intel-8008-assembler` | A port of the Python back half. **`ir-to-intel-8008-compiler` has no in-repo dependent** (a search of every `Cargo.toml` finds only its own). `emit` has no arm for `IrOp::Or`, `Xor` or `Not`: the fall-through prints `; unsupported opcode: X` (finding F3). On the LANG106 delete list. The Rust assembler `assemble(text)` resolves code labels only (no data or `EQU` directive) and, like the Python one, has no data layout (F5). |
| Packager | `code/packages/rust/intel-8008-packager` | Exists; **not read for this spec and not depended on** (the corpus images are plain hex files; section 7). |
| Encoder / Route B backend | `code/packages/rust/intel8008-encoder/src/lib.rs`, `code/packages/rust/intel8008-backend/src/lib.rs` | Encoder: constants `HLT = 0x76`, `RET = 0x07`, `MVI_A`, `JMP`, `CAL` and `encode_mvi_a/jmp/cal`. Backend (176 lines): lowers only `const_*` (one 8-bit immediate into `A`) and `ret_*` / `ret_void` (to `HLT`); **everything else returns `BackendError::UnsupportedOp`**. |
| Oct front end, Rust | `code/packages/rust/{oct-lexer 0.1.0,oct-parser 0.2.0,oct-type-checker 0.1.0,oct-iir-compiler 0.9.0}` | Oct to `interpreter_ir::IIRModule`. **`in`, `adc`, `sbb`, `rlc`, `rrc`, `ral`, `rar`, `carry` and `parity` are `OctError::Unsupported8008Intrinsic`; `out(port, v)` lowers to `call_builtin "print_i64"`** (`compile_intrinsic`, `oct-iir-compiler/src/lib.rs`). |
| AOT driver | `code/packages/rust/lang-aot/src/lib.rs` | `compile_file_to_intel8008_bin(src, out, language)`: IIR, then `aot_core::infer` and `aot_specialise`, then `intel8008_backend::compile` per function. A real Oct file reaches the 8008 backend today, but only the `const`/`ret` subset survives it. |
| Kit, combinational | `code/packages/rust/hnl-bricks-comb/src/{arith,select}.rs` | `half_adder`, `full_adder`, `ripple_adder`, `incrementer`, `decrementer`, `subtractor`, `equal`, `is_zero`, `equals_const`, `mux_tree`, `decoder`, each in inline / `_module` / `_inst` forms. |
| Kit, sequential | `code/packages/rust/hnl-bricks-mem/src/seq.rs` | `register`, `regfile` (`RegFileCfg { regs, width, read_ports, write_ports }`, `regs` need not be a power of two), `up_counter`, `stack` (`StackCfg { depth, width }`: a **pointer-indexed ring with no full or empty tracking**, "exactly how the 4004's 3-deep call stack behaves"). |
| Brick kit core | `code/packages/rust/brick-kit/src/{key,registry,lock,check,...}.rs` | ING05 slice K1a (implemented). |
| Proof engine | `code/packages/rust/hw-proof/src/{domain,limits,refine,refine_prove,induct,enumerate,miter,mutate,brick,...}.rs` | `BvDomain` is in `domain.rs`. Limits (`limits.rs`): `MAX_ENUM_BITS = 30`, `MAX_ENUM_WORK = 2^30`, `MAX_STATE_BITS = 1024`, `MAX_REFINE_K = 8`, `MAX_REFINE_SOLVES = 4096`, `MAX_CANDIDATES = 256`, `MAX_CASES = 256`, `ROUTE_MAX_CONFLICTS = 50_000`. The refinement **case split of VER18 11.2 is pending in the engine** (`refine.rs` module comment: "The case split of 11.2 is **pending**"). |
| Lock-step | `code/packages/rust/cpu-lockstep/src/{state,oracle,adapters,runner,mutation}.rs` | **`ArchState` is 4004-shaped**: `REGISTER_COUNT = 16`, `STACK_DEPTH = 3`, a 4-bit-style `acc`. The `Oracle` trait (`reset`, `load`, `step`, `state`) is chip-generic. |
| Ingot-4 chip, as the pattern | `code/packages/rust/{ingot4-isa,ingot4-netlist,ingot4-oracles}`, `code/programs/rust/{ingot4-proofs,ingot4-golden}`, `code/specs/ISA-ingot4-step-model.md`, `code/specs/data/ingot4/golden/` | `Isa::step<D: BvDomain>`, `concrete` / `symbolic` / `defect` / `oracle` modules; block builders; netlist oracle; proofs program with receipts; golden corpus with `gen` and `check`. |
| Ingot-G1, as the second pattern | `code/packages/rust/{ingotg1-isa,ingotg1-netlist}` | `lane_step` and `array_step` on `BvDomain`, assembler, validator. |
| RAM oracle for the memory model | `code/packages/rust/block-ram` | The independent behavioural RAM that ING05 names as the oracle of `ram-model`. |
| **Not present** | | `ingot8-*` crates; `brick-models`, `brick-proofs`, `hnl-bricks-io`, `hnl-bricks-bus` (ING05 plans them); a Rust `oct-ir-compiler`; any `*.oct` file anywhere in the repository (Oct sources live only inside tests and specs); an `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla`, `isa-table`, `rom-cut`, `sram-port`, `input-sync` or `port-model` brick (ING05 slices B2, B3, B4, B12 are not on `main`); an Oct-to-8008 driver in Rust. |

---

## 3. Scope, measured rather than guessed

### 3.1 The question and the method

ING01 section 3.2 and ING04 section 1 set the rule: the subset is **measured from compiler
output**, never chosen from a datasheet. The question is: *which first-byte opcodes does the Oct
compiler actually put into an image?*

ING01 section 3.2 expected to take the histogram from Route B at parity with Route A. **Route B
cannot compile Oct beyond constants and returns** (section 2; finding F2), so the measurement uses
the one route that does, the **all-Python Route A**, end to end, and also runs the **Rust port of
its back half** over the same programs so the two can be compared (this is *measurement
scaffolding*; the spec proposes nothing in Python):

```
 Oct source (93 distinct programs)
   |  Python: oct_parser.parse_oct -> oct_type_checker.check_oct -> oct_ir_compiler.compile_oct(.., INTEL_8008_IO)
   |  Python: compiler_ir.print_ir                                        (<name>.ir)
   |
   |--- PRIMARY: Python back half -------------------------------------------------------------------
   |      IrToIntel8008Compiler().compile -> assembly text (<name>.asm) -> intel_8008_assembler.assemble -> <name>.hex
   |      (statics are given RAM addresses from 0x2000 by the tool, because the assembler cannot: F5)
   |
   |--- COMPARISON: Rust port of the back half ---------------------------------------------------------
   |      compiler_ir::parse_ir -> ir_to_intel_8008_compiler::IrToIntel8008Compiler.compile
   |      -> (same static patch) -> intel_8008_assembler::assemble                     (Rust crates)
   v
 Rust: static sweep of each image (instruction length rule copied from the simulator)
       dynamic run on intel8008_simulator::Simulator (two input-port stimuli, 200,000-step bound)
```

**Where the 93 programs come from.** Every string constant containing `fn main` in
`code/packages/python/oct-ir-compiler/tests/*.py` (93 distinct). That includes the complete
examples of OCT00; the rest are construct-level snippets (one operator, one intrinsic, one loop).
**They are unit-test programs, not application programs.** So the *set* of opcodes is a floor
(every construct the compiler has a test for) and **the counts are not a workload profile**.

**What transfers to Route B and what does not.** Only the **mnemonic families** (which instruction
kinds a correct Oct compiler needs) transfer to Route B. The **byte counts, the register
assignment (`v0=B ... v5=L`), the `MVI A,0; ADD r` move idiom and the `RFC` return trick are
Route A artefacts** and will differ. The subset gate of section 8.4 re-checks the set against Route
B output once it exists.

How to re-run, with the scripts and the commands: Appendix A.

### 3.2 Result: what compiled

| Stage | Python Route A (primary) | Rust back-half port |
|---|---:|---:|
| distinct Oct programs | 93 | 93 |
| compiled to IR (Python front end) | 93 | 93 |
| accepted by the code generator | 92 | 92 |
| rejected | 1 (`p079`: 12 distinct virtual registers, limit 6) | 1 (same) |
| assembled | 92 (**7 fail without the tool's static patch**, F5) | 92 (same 7) |
| programs with no operator emitted | 0 | **4** (`|`, `^` x2, `~`: F3) |
| image bytes, total / largest | 2,590 / 108 | 2,577 / 108 |
| runs (2 stimuli each) | 184 | 184 |
| runs reaching `HLT` / hitting the 200,000-step bound / simulator errors | 178 / 6 / 0 | 178 / 6 / 0 |
| bytes the oracle's length rule calls undefined in a static sweep | 0 | 0 |

**Read the run row with care.** "178 reached `HLT`, 0 errors" says **nothing about whether the
compiled programs are correct**. The 20 programs that use `out` execute a derailed instruction
stream (finding F4: `OUT 0`, `OUT 1`, `OUT 3`, `OUT 8` execute as `INR B`, `RLC`, `MVI B,imm` and
`INR D`; `OUT 3` assembles to `MVI B,imm` and swallows the next byte), so their run only shows that the simulator is
total. The static sweep also **desynchronises after `OUT 3`** (assembled as `MVI B`, a two-byte
instruction, whose operand the assembler emitted as the next instruction), so its "0 undefined"
holds for the byte stream the tool walks, not for the program the author wrote. The two stimuli
and the 200,000-step bound are choices of the tool.

Census of the sources themselves: 20 of the 93 use `out`; 13 declare a `static` (7 of these access it and are the 7 that cannot assemble); **61 use neither** (so nothing in the corpus
exercises the port or data-layout paths on 61 of 93 programs, and the 20 `out` programs are
miscompiled, so the corpus cannot serve as an end-to-end correctness test of those paths today).

### 3.3 Result: the opcode set

**Assembler mnemonics emitted by Python Route A** (static count over the 92 images' assembly;
**26 mnemonics**):

| Family | Mnemonics (count) |
|---|---|
| moves | `MOV` 320, `MVI` 574 |
| ALU, register form | `ADD` 308, `ADC` 3, `SUB` 2, `SBB` 2, `ANA` 2, `ORA` 2, `XRA` 2, `CMP` 18 |
| ALU, immediate form | `ACI` 3, `CPI` 17, `XRI` 1 |
| control flow | `JMP` 27, `JTZ` 30, `JTC` 5, `JFP` 1, `CAL` 102, `RFC` 119 (used as the unconditional return; F7), `HLT` 92 |
| rotates | `RLC` 2, `RRC` 1, `RAL` 2, `RAR` 2 |
| ports | `IN` 8 (ports 0, 3, 5, 7), `OUT` 20 (ports 0, 1, 3, 8) |

**Difference from the Rust port:** the port produces 24 mnemonics: it lacks `XRA` and `XRI`, and
has `ORA` 1 and `MOV` 312 (`ORA` 2 and `MOV` 320 in Python, the extra `MOV`s being the operand
loads of the four dropped operators). That difference is a **port-parity bug in the Rust crate**
(F3), not a property of Oct.

**Emit sites in the code generators** (read, the closed set of mnemonics each can ever print):
Python `codegen.py`: the 26 above plus **`ADI` and `JFZ`** (28). Rust port: 27 (the 24 plus `ADI`,
`ANI`, `JFZ`). **Never emitted by either:** `INR`, `DCR`, `ORI`, `SUI`, `SBI`, `RST`, every
conditional call, every conditional return other than the `RFC` trick, and the `JFC`, `JTS`,
`JFS`, `JTP` jumps.

**Opcode bytes in the Python images** (51 distinct static, 51 dynamic; `s` = static count, `p` =
programs, `d` = dynamic count over the two stimuli; the family is what `intel8008-simulator`
itself decodes the byte to). Bytes marked ^ are the four the Rust port cannot produce
(`0xab 0xac 0xb3 0xec`); `*` marks counts that differ in the Rust port (`0x4f`: 48/35/90002;
`0x7a`: 72/54/78836).

| Byte | Decodes to | s | p | d | Byte | Decodes to | s | p | d |
|---|---|---:|---:|---:|---|---|---:|---:|---:|
| `0x00` | INR B (alias of `OUT 0`; F4) | 11 | 11 | 22 | `0x7b` | MOV A,E | 17 | 11 | 110 |
| `0x02` | RLC (also `OUT 1`; F4) | 9 | 8 | 524 | `0x7c` | JMP | 27 | 17 | 464098 |
| `0x03` | RFC (the return) | 119 | 92 | 13098 | `0x7d` | MOV A,L | 1 | 1 | 2 |
| `0x06` | MVI B (also `OUT 3`) | 94 | 92 | 188 | `0x7e` | CAL | 102 | 92 | 13106 |
| `0x0a` | RRC | 1 | 1 | 2 | `0x81` | ADD C | 297 | 92 | 118728 |
| `0x0e` | MVI C | 161 | 69 | 18218 | `0x83` | ADD E | 2 | 2 | 4 |
| `0x10` | INR D (alias of `OUT 8`; F4) | 2 | 2 | 50000 | `0x84` | ADD H | 4 | 2 | 38 |
| `0x12` | RAL | 2 | 2 | 18 | `0x86` | ADD M | 5 | 4 | 12910 |
| `0x1a` | RAR | 2 | 2 | 18 | `0x8b` | ADC E | 3 | 3 | 6 |
| `0x26` | MVI H | 11 | 7 | 25822 | `0x91` | SUB C | 1 | 1 | 10 |
| `0x2e` | MVI L | 11 | 7 | 25820 | `0x93` | SUB E | 1 | 1 | 2 |
| `0x3e` | MVI A | 297 | 92 | 130496 | `0x9b` | SBB E | 2 | 2 | 4 |
| `0x41` | IN 0 | 5 | 5 | 50022 | `0xa3` | ANA E | 2 | 2 | 4 |
| `0x44` | JTC | 5 | 5 | 10 | `0xab` ^ | XRA E | 1 | 1 | 2 |
| `0x4c` | JTZ | 30 | 17 | 15540 | `0xac` ^ | XRA H | 1 | 1 | 16 |
| `0x4f` * | MOV C,A | 52 | 38 | 90024 | `0xb3` ^ | ORA E | 1 | 1 | 2 |
| `0x57` | MOV D,A | 92 | 70 | 77152 | `0xb7` | ORA A | 1 | 1 | 2 |
| `0x58` | JFP | 1 | 1 | 2 | `0xb8` | CMP B | 2 | 2 | 4 |
| `0x59` | IN 3 | 1 | 1 | 2 | `0xb9` | CMP C | 9 | 7 | 1308 |
| `0x5f` | MOV E,A | 47 | 40 | 136 | `0xba` | CMP D | 2 | 2 | 4 |
| `0x67` | MOV H,A | 26 | 24 | 76 | `0xbb` | CMP E | 5 | 5 | 10 |
| `0x69` | IN 5 | 1 | 1 | 2 | `0xcc` | ACI | 3 | 3 | 12906 |
| `0x6f` | MOV L,A | 3 | 3 | 6 | `0xec` ^ | XRI | 1 | 1 | 2 |
| `0x77` | MOV M,A | 6 | 5 | 12910 | `0xfc` | CPI | 17 | 13 | 14224 |
| `0x79` | IN 7 (also `MOV A,C`; F8) | 1 | 1 | 2 | `0xff` | HLT | 92 | 92 | 178 |
| `0x7a` * | MOV A,D | 76 | 57 | 78858 | | | | | |

**Reading the table.**

* The register-register moves use the destinations `C`, `D`, `E`, `H`, `L`, `M` and `A` only (`MOV
  x,A` for `C D E H L M`, `MOV A,r` for `D E L`); `MOV B,A` never appears because `B` is the
  constant-zero register. `MOV A,M` is never emitted because that byte is `CAL` (F8).
* **`0x00` and `0x10` exist only as mis-encoded `OUT`s** (the `OUT 0` and `OUT 8` of F4). A correct
  compiler would not emit `INR B` or `INR D` in these programs; they are in the table because the
  measured *bytes* are in the images, not because Oct needs `INR`. They are excluded from the
  "needed" tier below. `0x02` and `0x06` are partly mis-encoded `OUT 1` and `OUT 3` too (and
  partly real `RLC`, `MVI B`).
* Dynamic counts are dominated by a few busy `loop {}` programs and are not a profile.
* **Minus the two F4 artefact bytes (`0x00` and `0x10`), the opcode bytes a correct Oct compiler needs
  from this corpus are 49** (51 minus 2; `0x02` and `0x06` kept because real uses exist).

### 3.4 Findings: where the existing code surprised us

Marked **V** (verified by running), **S** (verified by reading source). IDs are used throughout.

| # | Finding | Evidence | Consequence |
|---|---|---|---|
| **F1** | **The Rust Oct front end cannot produce 8008 programs.** `in`, `adc`, `sbb`, `rlc`, `rrc`, `ral`, `rar`, `carry`, `parity` are `Unsupported8008Intrinsic`; `out(port, v)` becomes `call_builtin "print_i64"` and ignores the port (`compile_intrinsic`; pinned by `oct_8008_intrinsic_reports_frontend_error` in `lang-aot`). OCT02 listed this as a V1 non-goal. | S | The Oct 8008 profile (slice I8-07) is new front-end work, not a flag |
| **F2** | **The Rust 8008 backend compiles only `const_*` and `ret_*`.** `lang_aot::compile_file_to_intel8008_bin` succeeds on a constant program and returns `UnsupportedOp` for anything with an add. | S | ING03 H1 is a prerequisite (section 9) |
| **F3** | **The Rust port of the back half drops `\|`, `^` and `~`** (the Python original handles them). `ir_to_intel_8008_compiler::IrToIntel8008Compiler::emit` has no arm for `IrOp::Or`, `Xor` or `Not`; the fall-through prints `; unsupported opcode: OR` as an assembly comment and continues. Measured: **4 of the 92 compiled programs** (`p023` `\|`, `p024` and `p076` `^`, `p025` `~`) assemble to images without the operator, and the Python crate compiles the same four to `ORA r`, `XRA r`, `XRI 0xFF` (`codegen.py` lines 327 to 331). The Rust crate has **no in-repo dependent** and is on the LANG106 delete list, so this is **latent**, not a live miscompile. Tracked as #21762. | V | Not a blocker. The Ingot-8 plan neither depends on that crate nor inherits the bug; the **Route B backend must emit these operators** (the subset gate of 8.4 and the O5 corpus program test it) |
| **F4** | **`out(port, v)` executes as a different instruction.** Both the Python and the Rust assembler encode `OUT p` as the byte `p << 1`. Both oracles decode `OUT` only for `00 DDD 010` with `DDD >= 4`, with port `(opcode >> 1) & 0x1F`; so only **ports 17 (`0x22`) and 21 (`0x2A`)** are reachable (25 and 29 decode but fall outside the 24 latches and write nothing). The assembler's own comment says "only ports 17 and 21 are simulator-compatible". OCT00 documents ports 0 to 23 and its examples use `out(0, ..)` and `out(1, ..)`. In the corpus **all 20 `out` programs use ports 0, 1, 3 or 8**, so **every one is miscompiled**: `OUT 0` is `0x00` (`INR B`, which corrupts the constant-zero register), `OUT 1` is `0x02` (`RLC`), `OUT 3` is `0x06` (`MVI B,imm`, swallowing the next byte), `OUT 8` is `0x10` (`INR D`). Tracked as #21760. **Fixed in the Rust assembler by I8-06a** (only `OUT 17`/`OUT 21` assemble; other ports are a typed error; the Python assembler is frozen and unchanged; Oct programs using other ports now fail at assembly until I8-08e). | V + S | Oct's documented output surface cannot run on the oracles' encoding; **owner decision Q1** (default accepted 2026-12-17: ports 17 and 21 only) |
| **F5** | **No route has a data layout.** The validator checks `IrProgram.data` for size only; codegen emits `MVI H, hi(X)` / `MVI L, lo(X)`; neither assembler has a data label or `EQU`. Every static access leaves `hi(X)` undefined: **7 of 93 programs fail to assemble in both languages** (`p014 p015 p070 p071 p072 p073 p077`). OCT01 specifies statics from `0x2000` and an initializer block; no code does either. Tracked as #21763. | V | The driver must lay out RAM itself (slice I8-08b) |
| **F6** | **Register pressure.** More than six virtual registers is rejected (1 of 93; the Python and Rust validators agree). Documentation disagrees about the register map: the Python `oct-ir-compiler` README says `v2` maps to `B`; OCT01 says `0 -> B ... 3 -> E`; both code generators use `v0=B, v1=C, v2=D, v3=E, v4=H, v5=L`, and the Python validator's own message says "B, A, C, D, E and one spare; H and L are reserved". The code is what was measured. | V + S | The Route B allocator is a fresh design (ING03 H1) |
| **F7** | **Three encodings of "return", two of "halt".** The encoder's `RET` constant is `0x07`, which both oracles decode as `RTC` (return if carry **set**); the assembler's `RET` is `0x03`, i.e. `RFC` (return if carry clear), correct only because the generator emits `MVI A,0; ADD C` first, which clears carry; the oracles' own unconditional `RET` is `0x3F`. `HLT` is `0x76` in the encoder and `0xFF` in the assembler; both halt in both oracles. Tracked as #21761. **`RET` fixed by I8-06a**: the encoder and the Rust assembler both emit `0x3F` now; `HLT` keeps its two spellings. | S | Ingot-8 implements all of them (they are oracle-defined); the driver picks one per instruction (section 8) |
| **F8** | **The oracles' opcode map is irregular, and `MOV` has holes.** 193 of 256 first bytes are defined, 63 are not (`UnknownOpcode`). Group `01` is shared: `MOV r,r` has only **37** valid slots because `01 DDD 001` is `IN`, `01 DDD 0x0` with `DDD <= 3` is a conditional jump or call, `0x7C` is `JMP`, `0x7E` is `CAL`, `0x76` is `HLT`. So `MOV A,C` (`0x79`) is `IN 7`, `MOV A,H` (`0x7C`) is `JMP`, `MOV A,M` (`0x7E`) is `CAL`. The code generator knows (`load_a` uses `MVI A,0; ADD r`). Both oracles agree on all 256 bytes (`completion_contract.rs`). | V + S | The decoder is an *irregular* table, not a field decode: the `decode-pla` brick generated from `isa-table` is the right tool, and the table needs an independent anchor (section 5) |
| **F9** | **Conditional returns alias.** `00 DDD 011` and `00 DDD 111` use `DDD & 3` as the condition, so `0x23` is `RFC` as well as `0x03`; `0x3F` is the unconditional `RET`. 15 opcode bytes mean "conditional return". | S | The ISA table lists aliases |
| **F10** | **`IN` and `OUT` are port-decoded in the opcode.** `IN` has 8 opcodes (ports 0..7), `OUT` 4 (17, 21, 25, 29), of which two write a latch. Ports are *environment*, not CPU. | S | Ports are part of the bus cut (section 4.2) |
| **F11** | **Reset state.** `reset()` zeroes registers, the stack, depth, flags (so `parity = false` although the parity of zero is even) and the output latches; it keeps memory and input latches. `run()` clears memory first. | S | The ISA model's `Init` and the reset proof use exactly this state |
| **F12** | **The stack is a rotating shift register, not a ring.** `stack[0]` is the PC; `CAL` shifts every entry deeper and loses `stack[7]`; `RET` shifts up and **writes `0` into `stack[7]`**; `stack_depth` saturates at 7 and stops at 0, but the shifts happen regardless. The kit `stack` brick is a pointer ring with no zeroing and no depth. They agree on return addresses up to 7 deep and differ on overflow history and on underflow. Both oracles expose all eight words in `Intel8008State`. | S | Section 4.1 and question Q6 |
| **F13** | **An instruction that crosses `0x3FFF` is an error in both oracles** (`TruncatedInstruction`, before any state changes); a 14-bit program counter wraps. **Precedence** (observed by I8-03, `tests/boundary.rs`, both oracles): an undefined first byte at `0x3FFF` is `UnknownOpcode`, not `TruncatedInstruction`; every 2- or 3-byte instruction is refused at `0x3FFF` and every 3-byte one at `0x3FFE`. | S + V | Section 4.1 (decision), question Q9; the contract is `ISA-ingot8-step-model.md` section 6 |
| **F14** | **`cpu-lockstep`'s `ArchState` is 4004-shaped** (16 registers, 3-deep stack, `acc`). | S | Slice I8-05 |
| **F15** | **The oracle's flop count includes the memory.** `FLIP_FLOP_COUNT = 131_504 = 16,384 x 8 (memory) + 432`; and `432 = 56 (regs) + 4 (flags) + 112 (stack, 8 x 14) + 3 (depth) + 1 (halt) + 256 (8 input + 24 output port latches)`. Without the ports, the **architectural state is 176 flops**. | S + arithmetic | Section 4.1 |
| **F16** | **`MAX_REFINE_K = 8`** (`hw-proof/src/limits.rs`). A three-clock bus cycle makes the longest instruction 9 clocks. | S | Section 6.5, question Q4 |
| **F17** | **Recursion is rejected statically** by `intel-8008-ir-validator` (`check_call_depth`; "recursive call graphs are caught first and always rejected"), and nesting beyond 7 is an error. The Rust Oct front end supports recursion (the LANG VM has no such limit). | S | The Oct 8008 profile must refuse recursion with a precise error (section 8) |
| **F18** | **`LOAD_ADDR` overwrites `H` and `L`, which are also variables.** `v4` and `v5` map to `H` and `L` (the codegen's own comment: "careful: memory ops use H:L"), reachable as the third and fourth function argument (locals reach only `v2` and `v3` before the six-register limit trips). Every static access starts with `MVI H, hi(X); MVI L, lo(X)`. Test, run on the Python route with the static patch (scratch, `t/q4.oct`): `static S; fn f(a, b, c) { S = a; return c; }  fn main() { S = f(1, 2, 7); }` assembles and runs but **leaves `S = 32`, not 7** (`c` lived in `H`, which `hi(S) = 0x20` overwrote). | V | A function with three or more parameters that touches a static is miscompiled. The Route B allocator must not allocate `H`/`L` across memory access (the 8008 has no other address register); a regression test is part of the corpus (O12) |

### 3.5 The oracle profile (what "defined" means for Ingot-8)

| Item | Ingot-8 behaviour | Source |
|---|---|---|
| Register file | `A B C D E H L` 8-bit; `M` is memory at `{H[5:0], L}` (14 bits; `H[7:6]` ignored) | `hl_address` |
| Flags | `CY Z S P`. `Z = (result == 0)`, `S = result[7]`, `P = even parity` (true when the number of ones is even); ALU ops set all four; **`INR`/`DCR` leave `CY` alone**; `ANA XRA ORA` clear `CY`; `SUB SBB CMP` set `CY` to **borrow** | `compute_flags`, `alu_op` |
| Rotates | `RLC RRC` rotate `A` and set `CY` to the bit that moved; `RAL RAR` rotate through `CY`; **no Z/S/P update** | `rlc`, `ral`, ... |
| `PC` | 14 bits; `JMP/CAL` targets use 8 low bits and `addr_hi & 0x3F` | `step` |
| Stack | the 8-word rotating stack of F12, depth saturating at 7 | `push_and_jump`, `pop_return` |
| Conditions | `C Z S P` = `ccc` 0..3; `F` forms jump when the flag is clear, `T` forms when set | `condition_met` |
| `RST n` | one-byte call to address `n * 8` (push the return address, load the program counter) | `step` |
| Halt | `0x76` and `0xFF`: `halted` is set; a further step is `Halted` | `step` |
| I/O | `IN p` loads `A` from port `p` (0..7); `OUT` decodes per F4 (ports 25 and 29 decode and write nothing) | `step` |
| Undefined byte | `UnknownOpcode`, **state unchanged** | `instruction_length` |

### 3.6 The subset: decisions, and the reason for each

**Decision (coordinator, overridable by the owner): implement all 193 defined first bytes.** There
is then no "defined but unimplemented" class: the netlist matches both oracles on every defined
byte, and only the 63 undefined bytes fault. An earlier draft of this section left `RST` out; the
saving was a constant-address program-counter load (a few gates) and the cost was a special
class in the lock-step runner. Not worth it.

**This amends ING01 section 3.2.** ING01 asks for a decision per unmeasured opcode: "implement,
decode as a defined `NOP`, or decode as `HLT`". Ingot-8 takes a **fourth outcome that ING01 did not
list: undefined opcodes fault** (visible `FAULT` flop and pin, atomic, state unchanged), which
reproduces the oracles' `UnknownOpcode` and is distinguishable from `HLT`. `NOP`-decode was
rejected because it would silently run a program the oracles refuse.

**Tiers.** The tiers say *why a byte is in the decoder*, not whether it is: all are implemented.

| Tier | Bytes | Why it is there | Evidence status |
|---|---|---|---|
| **M, measured (Oct-emitted)** | the 49 bytes of section 3.3 that a correct compiler needs, covering 26 mnemonics | the Python Route A emits them over the corpus | **measured** (Route A) |
| **N, needed** | `ANI`, `ORI`, `ADI`, `SUI`, `SBI` and the remaining conditions for jumps, `CAL` and returns | Oct's `\|` (`ORA`), `^` (`XRA`), `~` (`XRI 0xFF`; **measured**: `p025` compiles to `XRI` in the Python route), unsigned compare and borrow; the immediate forms are emit sites the corpus does not reach (`ADI`) or that a better compiler will use | `ORA`, `XRA`, `XRI` are already in tier M (measured); the rest (`ANI`, `ORI`, `SUI`, `SBI`, other conditions) is **inferred** |
| **O, oracle-only** | `INR`/`DCR` (all 16 incl. `M`), `RST` (8), conditional calls and returns, `MOV r,M`/`MOV M,r` forms the compiler avoids, all 8 `IN` ports, all 4 `OUT` opcodes | defined by both oracles; hand-written directed tests and the constrained-random stream use them; implementing them is one table row each | **oracle-defined**, none measured |

**Implemented: 193 of 193 oracle-defined first bytes.**

| Class | Opcodes | Bytes | Bus cycles (4.4) |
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
| `RST` | 8 | 1 | 1 |
| `HLT` (`0x76`, `0xFF`) | 2 | 1 | 1, then stopped |
| **Implemented total** | **193** | | |
| undefined (F8) | 63 | | **fault** |

**What happens on an undefined byte.** The core **faults**: the `FAULT` and `HALTED` flops are set,
**no architectural state changes** (the program counter is not advanced: the sequencer decides
"defined" from the byte on `ui_in` before the increment commits; section 4.4), the bus goes idle
and the `FAULT` pin rises. Only reset leaves the state. The ISA model's `step` returns `fault = 1`
and the state with `halted = fault = 1` and everything else unchanged.

**Second corpus.** ING01 also has the C0 subset on Ingot-8 (section 6 of ING01, "the SIR27 integer
core"). It does not exist yet; **when it does, its opcode histogram is re-taken and compared with
the 193 as a regression gate** (slice I8-11). Nothing in this spec waits for C0.

---

## 4. Microarchitecture

### 4.1 State, datapath and the stack

| State | Width | Flops | Notes |
|---|---:|---:|---|
| `A B C D E H L` | 7 x 8 | 56 | one register file, 2 read ports, 1 write port (index map below) |
| flags `CY Z S P` | 4 | 4 | reset to 0 (F11) |
| stack words 0..7 | 8 x 14 | 112 | **word 0 is the program counter** |
| stack depth | 3 | 3 | saturating 0..7 |
| `HALTED`, `FAULT` | 2 | 2 | |
| **Architectural total** | | **177** | the oracles' 176 (F15) plus `FAULT` |
| microarchitectural: `IR` (8), operand latch (8), bus phase (2), cycle index (2) | | 20 | invisible to the ISA model |
| **Total (estimate)** | | **about 197** | ING01 section 3.3 said "roughly 230"; this design needs no address-high latch, no output register and no on-chip `READY` synchroniser (4.3) |

**Register index map.** The oracles number registers by instruction code: `B=0 C=1 D=2 E=3 H=4 L=5`,
code 6 is `M` (memory, never a register), `A=7`. The `regfile` brick of `regs = 7` has storage
slots 0 to 6, so **storage index = code for codes 0 to 5, and `A` (code 7) is slot 6**; code 6 never
addresses the register file (the decoder diverts it to the bus). The map is part of the
`decode-pla` output and of the abstraction function.

**Datapath.** 8 bits wide. The ALU adds, subtracts and logic-combines `A` with a second operand
chosen from a register, the read data on `ui_in` (for the last bus cycle of the instruction), or the
operand latch. `PC` and the return stack are one 8 x 14-bit shift structure plus a 14-bit
incrementer on word 0 (for the byte fetches) and a load path for jump, call and `RST` targets.

**The stack decision (question Q6).** The oracles expose all eight words and the depth
(`Intel8008State`), and F12 shows the real semantics are a *rotating* stack with zero-fill on
return. Default: **a literal push-down shift register** (new brick `pushdown-stack`, depth 8,
width 14) so the abstraction function is the identity on the 112 + 3 stack bits and the overflow
and underflow behaviour is bit-for-bit the oracles'. The alternative is the existing kit `stack`
(a 7-slot ring plus a separate 14-bit `PC` register: 98 + 14 flops, 7:1 read mux). It is smaller
to build, but its abstraction function must unrotate the ring and the zero-on-return rule needs an
extra write, so the refinement proof is harder, and it does not match the oracles' observable
stack words.

**Reset.** Asynchronous, every state flop to 0 (the oracles' reset, F11): `PC = 0`, all stack
words 0, depth 0, flags 0 (including `P = 0`), registers 0, `HALTED = FAULT = 0`, phase code 0
(which is `T1`; 4.3), cycle index 0. `IR` and the operand latch also reset to 0 (not architectural).

**The `0x3FFF` boundary (F13, question Q9).** The oracles reject an instruction that would cross
the end of memory. The netlist's 14-bit counter wraps. Default: **the netlist wraps; the ISA model
wraps (the same arithmetic); the lock-step corpus never runs there; the difference is recorded as
an `OBSERVED:` finding** (ING04's F8 precedent). A fault on the carry-out of the fetch incrementer
cannot be atomic, because earlier bytes of the instruction have already moved the program counter.

### 4.2 Memory: external, and why

All code and data live **outside** the netlist, in one 16 KiB, 14-bit-addressed space, exactly as
both oracles model it (one array serves fetch and data). Deployment convention from OCT01:
`0x0000..0x1FFF` is ROM (code and the static initializer), `0x2000..0x3FFF` is RAM (statics). The
chip does not know the split.

* **Why not on die.** The oracle's own flop count is dominated by 131,072 memory flops (F15).
  ING05 caps `ram-flops` at 1,024 state bits (`MAX_STATE_BITS`, 2.9), so a checked on-die RAM is
  at most 128 bytes. In the corpus 13 of 93 programs declare statics at all. The honest default is
  **no RAM and no ROM on die**.
* **The cut.** Memory is a *port cut* (ING00 section 2, rung 2): the proof sees the netlist's bus
  outputs and takes the read data as a free input constrained only by the contract. The contract
  is assumption ids, **proposals** (not checked results; they carry no rung):
  `gate.memory.external-ram-contract` (ING01 section 3.4: a read returns the value of the last
  write to the same address, or the loaded image if none; the ING05 `sram-port` + `ram-model`
  contract, oracle `block-ram`), `gate.memory.external-rom-combinational` (ING00 section 6.2,
  extended to "answers within the bus cycle") and `gate.bus.ready-synchronous` (4.3). They are
  discharged **per deployment** by a port-cut statement, not by this repository's proofs. I/O ports
  are part of the same cut: the 8 input ports and 24 output latches are environment (F10),
  modelled by a `port-model`.
* **Not on `main`.** The ING05 bricks `rom-cut` (slice B2), `sram-port` and `ram-model` (B3) and
  `input-sync` (B4) are **planned, not present**; every statement below that cites them is
  conditional on those slices.
* **Optional later: an on-die RAM window** (128 bytes of `ram-flops` at `0x2000`) is Ingot-8M's
  business (ING01 section 5), not part of this spec's default (question Q8).

### 4.3 Bus and pin model

**The bus cycle.** One *bus cycle* is three clocks, `T1`, `T2`, `T3`; `T3` repeats while the
`READY` input is low. An instruction is one to three bus cycles. The two phase flops hold the
codes `T1 = 00`, `T2 = 01`, `T3 = 10`; **code `11` is unreachable** (invariant 1, 6.4).

```
 clock:        T1            T2                      T3                 (T3 repeats while READY = 0)
 uo_out[7:0]   addr[7:0]     {type[1:0], addr[13:8]}  write data (W=1), else 0x00
 ui_in [7:0]   (ignored)     (ignored)               read data, sampled at the end of T3 (when READY = 1)
 uio[1:0] PH   01            10                      11                 (out)  bus phase pins
 uio[2]        W   (out)     write or OUT cycle, valid from T1
 uio[3]        HALTED (out)
 uio[4]        FAULT  (out)
 uio[5]        READY  (in)    tie high when unused; MUST be synchronous to the clock (below)
 uio[7:6]      reserved (out, 0)

 type: 00 instruction fetch   01 memory data read   10 memory data write   11 I/O  (W=0: IN, W=1: OUT)
 I/O cycles: addr[4:0] is the port number (IN: 0..7; OUT: the 5-bit field of F4), addr[13:5] = 0
```

**Pin phase versus flop phase.** The phase *pins* are `PH = 00` when the core is halted or faulted
(**bus idle**: `PH = 00`, `W = 0`, `uo_out = 0`) and otherwise `phase_code + 1` (`01`, `10`, `11` for
`T1`, `T2`, `T3`). So the reset value of the phase flops (code 0, `T1`) shows on the pins as `01`
as soon as reset releases, and `00` means only "idle". Code `00` of the *pins* is thus a legal
state that the pin-level invariant allows.

**READY is synchronous.** `READY` is sampled **directly**, with no synchroniser inside the core: a
two-flop synchroniser would delay it by two clocks, and then "T3 repeats while `READY` is low"
would be false by two clocks. The protocol therefore **requires `READY` to change only just after
a rising clock edge** (assumption `gate.bus.ready-synchronous`, a board contract). A board with an
asynchronous wait source puts an `input-sync` brick (ING05 B4, not on `main`) in its wrapper and
accepts the two-clock delay in its own timing, outside the core's claims. Because `READY` is declared synchronous, ING05 rule 8 (every asynchronous pin passes through `input-sync`) does not flag it; the rule applies only to a board that cannot meet the synchronous contract.

*Design rule, inherited from ING04 section 5.2 rule 2:* **no bus output depends combinationally
on `ui_in`**; read data reaches only registered state or state-enable logic. The one allowed
internal use of `ui_in` is the "defined?" decision of 4.4.

**This differs from ING01 section 3.4's sketch** in one respect that matters: ING01 put data on
the bidirectional pins and left no output for the phase. With the address multiplexed over all
eight outputs, an external latch cannot tell `T1` from `T2` without a phase pin, and 24 pins do
not leave room for a bidirectional data bus *and* a phase. Splitting read data (`ui_in`) from
write data (the `T3` slot of `uo_out`) frees `uio[1:0]` for the phase. Cost: three clocks per bus
cycle and an external address latch (two registers of 8 and 6 bits).

**Tiny Tapeout profile.** The pins above; one clock; `rst_n` asynchronous reset (ING05 B9
`reset-sync` is the planned brick for a synchronised release; slice I8-30). Memory, ROM and ports
live on the demo board, the same arrangement as ING04 P3. The tile count is an estimate (4.7) and
**the tile size and pin counts must be re-verified against current Tiny Tapeout documentation**
before any commitment (PF46 7.2); payment and submission are owner actions.

**FPGA profile.** The same netlist wrapped by (a) an address latch built from the phase pins,
(b) a 16 KiB block RAM initialised from the image, (c) 8 input and 24 output port registers, (d)
`READY` tied high. The wrapper is **outside** the "only our gates" claim and states so (ING01
section 3.4).

### 4.4 Execution model and cycles per instruction

**One execute point, stated once.** This is the single rule that 4.1, 4.3, 4.5 and 6.5 all use.

1. **Decode input.** The decoder reads `dec_in`, where `dec_in = ui_in` **in bus cycle 0** (the
   first fetch, at the end of its `T3`) and `dec_in = IR` in every later cycle. `IR` is loaded from
   `ui_in` at the end of `T3` of cycle 0. (One 8-bit 2:1 mux in front of the single `decode-pla`.)
2. **Commit point.** All architectural flops **except the program counter, depth and stack during a
   fetch** change only at the end of `T3` of the instruction's **last** bus cycle (the
   `(cycle = n-1) and (phase = T3) and READY` clock). The last cycle's read data (`ui_in`) feeds the
   ALU `B` input directly (immediate byte, `M` operand, `IN` data); earlier bytes wait in the
   **operand latch** (the low address byte of a jump or call; the immediate of `MVI M`; the value
   read by `INR M`/`DCR M`, whose write-back is computed from the latch). Write data of a
   write cycle comes from a register or the latch, never from `ui_in`.
3. **Program counter.** At the end of `T3` of each *instruction fetch* cycle the program counter
   (stack word 0) is incremented, **but in cycle 0 only if `defined(dec_in)` holds**. An undefined
   first byte therefore does not advance the program counter: the core sets `FAULT` and `HALTED`
   instead (this is what makes the fault atomic, 3.6). Jump, call and `RST` targets and returns
   load word 0 at the commit point and override the increment.
4. **Wait states.** A clock with `phase = T3` and `READY = 0` **changes no flop at all** (every
   flop, including `IR`, the latch, the phase and the cycle index, has `READY` in its enable). The
   outputs, which depend only on state, are unchanged.
5. **Halted.** While `HALTED = 1` every flop holds and the bus is idle.

Clocks per instruction = 3 x (bus cycles) with `READY` high. **A function of the first byte only**,
so data-independent (ING01 section 3.5):

| Instruction class | Bus cycles (type, in order) | Clocks |
|---|---|---:|
| `MOV r,r`, ALU `r`, rotates, `INR/DCR r`, returns (taken or not), `RST`, `HLT`, fault | IF | 3 |
| `MOV r,M`, ALU `M` | IF, MR | 6 |
| `MOV M,r` | IF, MW | 6 |
| `MVI r`, ALU immediate | IF, IF | 6 |
| `IN p`, `OUT p` | IF, I/O | 6 |
| `INR M`, `DCR M` | IF, MR, MW | 9 |
| `MVI M` | IF, IF, MW | 9 |
| `JMP`, `CAL`, `Jcc`, `Ccc` (taken or not) | IF, IF, IF | 9 |

Maximum 9, minimum 3. A conditional jump, call or return spends the same clocks taken or not
taken (the condition only decides whether the program counter or the stack changes at the commit
point).

### 4.5 Block diagram

```
                       +--------------------------- seq-fsm (phase T1..T3, cycle 0..2, halted, fault) --------+
                       |  inputs: decode lines (from dec_in), READY      outputs: enables for ALL flops       |
                       +--------------------------------------------------------------------------------------+
   ui_in[7:0] --+--> dec_in mux (cycle 0: ui_in, else IR) --> decode-pla (generated from isa-table; 256 entries)
                |         ^                                          | control lines + defined
                +--> IR (8, loaded end of T3 of cycle 0)             |
                |                                                    v
                +--> operand latch (8) ----------------+---------------------------------------+
                |                                      v                                       v
                |        regfile 7x8 (2R1W) --A--> +----------+       +------------------+
                |           ^  ^  (brick)         | alu-slice |--8-->| result mux       |--> regfile write
                |           |  +--r--> B-select ->| x2 (new)  |      | (alu/rot/in/mov) |--> A
                |           |        (reg | latch | ui_in)     |      +------------------+
                |           |                     +----------+              ^ rotate-unit (new)
                |           |                        | cy,z,s,p
                |           |                        v
                |           |                  flags-unit (new) ---> cond select ---> taken
                |   addr mux: PC (stack word 0) | H:L | port ---> bus-mux8 (new) ---> uo_out (T1/T2/T3 slots)
                |                                                      ^
                +--- pushdown-stack 8x14 (new)  word 0 = PC;  incrementer (kit brick) on word 0
```

### 4.6 Blocks, bricks, and estimates

*All cell and flop counts are **estimates** from the ING04 method (count the logic of each block,
price nothing yet); **Yosys `stat` decides** (slice I8-28).* "Reuse" means a builder exists today
in the crate named; "kit plan" means ING05 lists the brick but its claim is not on `main`; "new"
means no builder exists. Brick names are ING05's (sections 4.1, 4.4).

| Block of Ingot-8 | ING05 brick or chip-local | Status | Parameters | Est. cells | Est. flops |
|---|---|---|---|---:|---:|
| register file A..L, 2 read, 1 write | `regfile` (`hnl-bricks-mem`) | builder reuse; claim by ING05 B1b (**not on main**) | `regs=7, width=8, read_ports=2, write_ports=1` | 160 | 56 |
| flags `CY Z S P` | register + `flags-unit` | `register` reuse; `flags-unit` **new** | width 4 | 40 | 4 |
| ALU: add, adc, sub, sbb, and, xor, or, cmp | 2 x `alu-slice` (4-bit, generate/propagate) over `ripple-adder`, `subtractor` | `alu-slice` **new** (extracted from Ingot-4's chip-local ALU, ING01 3.5); adders reuse | 2 slices | 190 | 0 |
| rotates | `rotate-unit` | **new** | width 8 | 45 | 0 |
| zero, sign, parity detect | `is_zero` (reuse) + parity tree inside `flags-unit` | partly new | width 8 | (in flags) | 0 |
| return stack and PC | `pushdown-stack` | **new** (Q6); the kit `stack` is the alternative | depth 8, width 14 | 310 | 115 |
| PC incrementer | `incrementer` | reuse | width 14 | 30 | 0 |
| condition select | `mux_tree`, `equals_const` | reuse | 4:1 + sense | 12 | 0 |
| instruction decode | `decode-pla` from `isa-table` | **new**, generated | 256 entries, about 25 control lines | 200 | 0 |
| sequencer (phase 2, cycle 2) and the `HALTED`, `FAULT` flops | `seq-fsm` | **new**, generated from a state table | 3 phases x 3 cycles | 80 | 6 |
| bus multiplexer | `bus-mux8` | **new**; 0 flops, pure logic | 14-bit address, 2-bit type, W | 60 | 0 |
| operand paths: ALU `B` select, write-data mux, `dec_in` mux, `IR` and operand latch | `mux_tree`, `register` | reuse | 8-bit | 130 | 16 |
| **Total (estimate)** | | | | **about 1,250** (range 1,100 to 1,650) | **about 197** |

**ING05 gaps (planned, not on `main`).** `rom-cut` (B2), `sram-port` and `ram-model` (B3),
`input-sync` (B4), `reset-sync` (B9) and `port-model` (no ING05 home yet; slice I8-25a proposes B4
as its home) are not present. They are needed only by the composition proof, the tape-out wrapper
and the FPGA profile, not by the core's own blocks.

**New bricks.** `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla`,
`isa-table` are named in ING05 4.4 / ING01 3.6 (ING05 holds them in one slice, B12, "XL: 3,500
across 3 PRs"). This spec **proposes amending ING05 section 7 to split B12 into B12a to B12e** and
**add one slice for `pushdown-stack`** (section 9; ING04 section 13.2 is the model). Kit bricks
reused: `regfile`, `register`, `incrementer`, `decrementer`, `ripple-adder`, `subtractor`,
`equal`, `is-zero`, `mux-tree`, `decoder`.

### 4.7 Size and silicon (estimate, to be replaced by Yosys)

Method of ING04 section 8: `dfrtp_1` about 25 um2 plus an enable `mux2_1` about 11 um2 per state
bit; logic cells about 6 to 7 um2 on average; a 1x1 tile is on the order of 0.018 mm2 at half to two
thirds utilisation. About 197 flops give about 7,100 um2; about 1,250 cells give about 8,000
um2; **about 15,000 um2 of cell area, roughly 0.85 tile, so about 1.3 to 1.9 tiles placed: plan
for 2 tiles (1x2), range 1.5 to 3.** ING01 section 3.8 said "likely 3-5 tiles", from 230 flops
and "a 256-way decode"; the difference is the smaller flop count and a decode priced at about 200
cells. *Both are estimates.* **Re-verify the tile size and limits** against current Tiny Tapeout
documentation before committing (PF46 7.2). A stack-depth parameter (ING01 3.8) is **not** taken,
because the oracles expose all eight words.

---

## 5. The executable ISA model: `ingot8-isa`

A crate `code/packages/rust/ingot8-isa`, on `BvDomain` (`hw-proof::domain`), mirroring
`ingot4-isa` and `ingotg1-isa` module for module:

| Module | Content (as in `ingot4-isa`) |
|---|---|
| `step` | `Isa::step<D: BvDomain>`: **one definition of what an instruction does**, written once, read in two domains |
| `state` | `State<V>`: `regs[7]`, `flags[4]`, `stack[8]` (14-bit words), `depth` (3), `halted`, `fault`; generic over the value type |
| `opcodes` | the opcode table: length, mnemonic, class, bus-cycle count, defined-or-not, register and condition fields, for all 256 first bytes. **The data is `code/specs/data/ingot8/isa-table.tsv` (slice I8-03, committed and compared against both oracles (exhaustive over the probe states) by `ingot8-isa-table-check`); this module is built from that file (for example `include_str!`), never hand-copied. It becomes the `isa-table` brick, and it is NOT independent of the decoder it feeds**; see "What anchors the table" below |
| `concrete` | scalar and bit-sliced evaluation (64 cases per call) for lock-step and exhaustive checks |
| `symbolic` | the same `step` as an AIG, for the miter, with an AND-count report |
| `oracle` | the model as a `cpu_lockstep::Oracle` |
| `defect` | deliberately broken rules, "the test of the test" (VER18 12.4.2 records 29 for Ingot-4) |
| `assembler` | a small assembler for the directed tests (the Rust 8008 assembler has the F5/F7 gaps; an Ingot-8 one is cheap and decouples tests from Route A) |

**The step signature** (a plan; the contract is `code/specs/ISA-ingot8-step-model.md`, slice
I8-03, written before any code, as `ISA-ingot4-step-model.md` was):

```
step(state, ext) -> (state', fx)

  ext = { b0, b1, b2 : the bytes at PC, PC+1, PC+2      (instruction fetch cycles)
          mval       : the byte at {H[5:0], L}           (the M read, MR cycle)
          pin        : the byte on the addressed input port }
  fx  = { cycles : 0 (halted stutter), 1, 2 or 3 bus cycles  (the CPI function of section 4.4)
          mem_we, mem_addr(14), mem_wdata(8)               (MW cycle)
          io_we,  io_port(5),  io_wdata(8)                 (OUT)
          fault }
```

The model contains **no memory**: `ext` is what the bus returned, so the same function is the
specification side of the refinement (section 6.5) and, composed with `ram-model`, of the
composition proof (section 6.6).

**What anchors the table (decoder independence).** Three artefacts say what each byte means, and
they are deliberately written differently:

1. `Isa::step` **decodes by its own `match`** on opcode fields (written once, by hand, from the
   oracle behaviour; it does *not* read the table).
2. The `isa-table` data (feeds `decode-pla`), written from the opcode-field rules of 3.5 and 3.6
   and **checked** against the oracles' behaviour per byte (length, memory access, port,
   condition field, bus cycles; slice I8-03), not from item 1. The one column copied from the
   oracles is `mnemonic`, a transcription of the oracle's own `Trace` string with the operand
   data removed.
3. The two oracles.

The anchors are: (a) the differential of item 1 against **both oracles** over all 256 first bytes
with randomised state, comparing the **full state effect**, not just length (so a wrong table row
cannot hide behind a right `match`); (b) slice I8-03 compares item 2 with both oracles on **length,
mnemonic, register fields, condition field, port field, memory read/write and bus-cycle count**
for every byte, and with the assembler's encoder for every mnemonic it can assemble; (c) the
whole-CPU refinement (6.5) compares the netlist, whose decoder is the PLA generated from item 2,
with item 1 on every defined byte. A table row wrong in the same way in item 2 and in both oracles
would survive, which is why "compatible" is defined by the oracles (section 1).

**Differential oracles** (ING00 gate G4, independent means separately written): **`intel8008-simulator`**
(`Simulator::step` and `snapshot`) and **`intel8008-gatelevel`** (`GateLevelCpu::step` and
`snapshot`; present). The two share *types* but not logic (section 2), so the model is compared
with both. The comparison runs over **all 256 first bytes** with **state-randomised** operands
(registers, flags, stack words and depth, H:L, memory bytes, port values), the ING04 10.3.1
lesson (an exhaustive-over-opcode test missed a page-end case because the state was not
randomised): stack depth forced to 0, 6, 7; `PC` at `0x3FFC..0x3FFF`; `H` with bits 7:6 set.
Where the model differs from an oracle by design (the 63 undefined bytes: the oracles return an
error, the model returns `fault = 1`; and F13 at `0x3FFF`), the case is tagged and counted, not
hidden. **All 193 defined bytes are compared for full state effect**, `RST` included.

Deliverables, as for Ingot-4: unit tests at 95% line and branch (ING00 G1); hostile-input
corpus (G2); `required_capabilities.json` empty, `#![forbid(unsafe_code)]` (G-sec).

---


## 6. Proof plan (VER18 terms)

Evidence words are `tested < bounded(N) < exhaustive < checked`. **Hardware stops at `checked`**
(ING00 section 3.1); this spec never claims more. Brick-level templates, sabotage sets and claims
belong to ING05; the table in 6.3 says what **this chip** needs from each and what it checks
itself. **A claim row exists only if its control can fail** (VER18 section 7): every row below
names a control that breaks the property *that row checks*.

### 6.1 The enumeration budget, stated exactly

From `hw-proof/src/limits.rs`: `MAX_ENUM_BITS = 30`, `MAX_ENUM_WORK = 2^30`. Work is
`(2^n / 64) x nodes` for `n` input-plus-state bits, so **a block is enumerable iff `n <= 30` and
`nodes <= 2^(36 - n)`**: 65,536 at 20 bits, 4,096 at 24, 1,024 at 26, 512 at 27, 64 at 30. **This
one rule is used everywhere in this spec** (6.2 and 6.3). Node counts are estimates until the
real AIG is built (about 2 AIG nodes per cell as a rule of thumb; not measured).

### 6.2 The epic's claim, checked

> "the last rung where every block can still be checked exhaustively at full width"

| Block | Input + state bits, full width | Node budget | Est. nodes | Exhaustive by the rule? |
|---|---:|---:|---:|---|
| ALU (`A` 8, `B` 8, op 3, carry-in 1) | 20 | 65,536 | about 400 | **yes**, `domain: full` |
| rotate unit (`A` 8, `CY` 1, op 2) | 11 | huge | about 100 | **yes** |
| flags unit (result 8, carry source, preserve) | about 12 | huge | about 100 | **yes** |
| condition select (flags 4, `cc` 2, sense 1) | 7 | huge | about 30 | **yes** |
| instruction decoder (`dec_in` 8) | 8 | huge | about 500 | **yes, all 256 bytes** |
| 14-bit incrementer | 14 | huge | about 60 | **yes** |
| sequencer (about 4 state + about 13 inputs) | about 17 | 2^19 | about 200 | **yes** (to be confirmed by the real count) |
| bus multiplexer (addr 14, data 8, phase 2, type 2, W 1; **0 flops**) | 27 | 512 | about 100 | **likely yes** (tight: if the real AIG exceeds 512 nodes, it falls to SAT with an exhaustive width-4 twin) |
| operand paths (`B` select: three 8-bit sources + 2 selects) | 26 | 1,024 | about 50 | **yes** |
| register file 7 x 8, 2R1W (56 state + 3+3+3 addr + 8 data + 1) | about 74 | none | | **no**: SAT; twin (2 x 2) exhaustive |
| push-down stack 8 x 14 (112 + 3 state, 14 data, 2 control) | about 131 | none | | **no**: SAT; twin (depth 3, width 2) exhaustive |
| the whole core (about 197 state bits + inputs) | more than 197 | none | | **no**: refinement by SAT (6.5) |

**Verdict.** The claim is **true for every combinational datapath, decode and bus block** (ALU,
rotate, flags, condition, decoder, incrementer, operand paths, very likely the bus multiplexer)
**and false for the wide sequential blocks**: the stack, the register file and the whole core.
(An earlier draft listed the bus multiplexer and a 14-bit program counter with load among the
failures; the multiplexer has no state and fits the work rule, and the program counter is stack
word 0, not a separate counter.) This is the same split as Ingot-4 (ING05 2.9: "real instances by
SAT, enumerable twins exhaustive"). The epic's sentence should be read "every combinational block,
at full operand width".

### 6.3 Obligations per block, with sabotage controls

Each row is one obligation of the VER18 kinds (`comb-equiv`, `step-equiv`, `reset`, `invariant`,
`refine`, `partition`). Per the lesson *a sabotage control must break the property the claim
actually checks*, each mutant below changes the output the claim compares, not an operation that
appears on both sides; and per *a single-cell mutation sweep finds dead logic functional tests
cannot*, the sweep slice (I8-26) retypes every cell of the chip-local blocks.

| Block | Claim | Method, rung | Sabotage control (must be rejected) |
|---|---|---|---|
| ALU | `comb-equiv` to the `BvDomain` ALU function on all `(op, a, b, cin)` (result and carry out) | `enumerated`, `domain: full` (20 bits) **and** `sat-drat` agreeing; `exhaustive` + `checked` | borrow polarity flipped on `SUB`; `ADC` ignores carry-in; carry output of `ANA` not forced to 0; one bit of the XOR path swapped; carry out of the high slice dropped |
| rotate unit | `comb-equiv` | `enumerated`, full (11 bits) | `RAL` and `RAR` swapped; rotate through `CY` forgotten in `RLC` |
| flags unit | `comb-equiv`: `Z`, `S`, `P` of the result; `CY` source select; `INR/DCR` preserve `CY`; rotates leave `Z/S/P` | `enumerated`, full | parity inverted; `S` taken from bit 6; `INR` updates `CY`; rotate updates `Z` |
| condition select | `comb-equiv` over `(flags, cc, sense)` | `enumerated`, full | `S` and `P` rows swapped; sense inverted for `cc = 3` |
| decoder (`decode-pla`) | `comb-equiv`: every control line and the bus-cycle count for **all 256 bytes** against the `isa-table` data; **plus** the VER18 11.2 `partition` claim: defined / undefined partition the 256 bytes, and each of the 193 defined bytes falls in exactly one instruction class | `enumerated`, full (8 bits); `exhaustive` | one table row wrong (a `MOV` slot aliased to `IN`, F8); a conditional-return alias dropped (F9); an undefined byte decoded as defined; `0x7E` decoded as `MOV A,M`; **`CMP` decoded with a register-write enable** (the flags-only rule is a decoder line, not an ALU property) |
| sequencer | `step-equiv` to the state-table model: next phase, next cycle, enables, including `READY` | `enumerated` if the real bit count fits, else `sat-drat` | `T3` does not repeat on `READY = 0`; a fault does not freeze the phase; the 3-cycle instructions stop after 2 |
| bus multiplexer | `comb-equiv` to the `bus-mux8` model: `uo_out` per phase and cycle type, `W`, idle encoding | `enumerated` (27 bits; else `sat-drat` + twin) | `T1` and `T2` slots swapped; `W` raised on a read; write data driven in `T1`; idle not zero |
| `pushdown-stack` | `step-equiv` to the rotating-stack model of F12 (push, pop, hold, load word 0); depth saturation | `sat-drat`; twin exhaustive | pop does not zero word 7; push does not shift word 7 out; depth saturates at 6 |
| `regfile` | cited: the ING05 `regfile` brick claim at these parameters, else re-run | `brick-cite` row or `step-equiv` (`checked`) | write to slot `i` also writes slot `i xor 1`; the second read port returns the first port's register; a write to slot 6 (`A`) is lost |
| PC incrementer | `comb-equiv` | `enumerated`, full (14 bits) | carry into bit 8 dropped |
| operand paths (write-data mux, `B` select, `dec_in` mux) | `comb-equiv` per source | `enumerated` by the 6.1 rule (the largest is 26 bits and about 50 nodes) | wrong source selected for `MVI M`; `dec_in` taken from `IR` in cycle 0 |

**The chip-local logic is checked by the chip; the bricks are cited.** Where the ING05
`conform` machinery is not yet available (it needs K3), the chip's own proof program re-runs the
claim and the citation is added when the brick claim lands (the `gate/ingot4/regfile-*`
precedent, ING05 B1b).

### 6.4 Reset and invariants

* **Reset (both forms of VER18 5.3).** From any state, one asserted reset clock reaches the
  documented state: every flop to 0 (`PC = 0`, stack words 0, depth 0, flags 0, registers 0,
  `HALTED = FAULT = 0`, phase code 0, cycle 0, `IR` and latch 0). Controls: a mutant whose `P`
  flop resets to 1 (the oracles' reset leaves `P = 0`, F11), one whose stack word 7 is not reset,
  one whose depth is not reset. About 197 state bits are within `MAX_STATE_BITS = 1024`.
* **Invariants** (VER18 5.5, `induction(k)`; base and step are each a `sat-drat` row). They are
  **state predicates only**; transition properties moved to 6.5. Each has a control that
  **breaks that very predicate**; the list is the *plan*, to be confirmed or cut by the proof:

  | # | Predicate | Control (reaches a state violating it) |
  |---|---|---|
  | 1 | the phase code is not `11` | a mutant whose `T3`-with-`READY` advance wraps `10 -> 11` on `cycle = 2` |
  | 2 | `cycle = 0` or `cycle < n(IR)`, where `n` is the bus-cycle count of the instruction in `IR` | `MOV r,M` counted as 3 cycles (the cycle index reaches 2 with `n = 2`) |
  | 3 | `FAULT` implies `HALTED` | a mutant whose fault sets `FAULT` only |
  | 4 | `stack[i] = 0` for all `i > depth` | pop that does not zero-fill word 7 |

  (An earlier draft also listed `depth <= 7`, a tautology on a 3-bit register, "HALTED freezes
  the state" and "READY low freezes the state", which are transition properties; they are removed
  or moved. **A 3-bit depth cannot violate "depth <= 7", so no control could fail.**)

  **Invariant 4 is probably decorative for the refinement.** With an identity abstraction and a
  literal shift-register model on the specification side, the stack's behaviour is the same on
  both sides whatever the contents of the tail are; VER18 12.4.2 found a comparable invariant
  decorative for Ingot-4. The plan is to **try the refinement without invariants first** and keep
  only conjuncts the refinement needs (VER18's need test); invariant 4 is kept only if it is
  needed, or as a documented property with its own `invariant` row if the alternative ring stack
  (Q6) is chosen. Earlier text that called it "the one the refinement actually needs" was
  unsupported.

### 6.5 Whole-CPU refinement

The VER18 5.6 form. **The ingredients** (using the single execute point of 4.4):

| Ingredient | Ingot-8 |
|---|---|
| `A`, `step_A` | `ingot8-isa::Isa::step` (section 5), `ext` as in section 5 |
| `Boundary(s)` | phase code `T1` and cycle index 0 (this includes halted states) |
| `Inv(s)` | the conjunction of 6.4 that the proof needs (possibly empty) |
| `abs(s)` | the identity on the 177 architectural bits (the `pushdown-stack` choice, Q6); `IR`, operand latch, phase, cycle are **not** in `abs` and are free at the boundary, because cycle 0 reads no stale `IR` (4.4 item 1) |
| `ext(i_1..i_c)` | `b0` is `ui_in` at the end of `T3` of cycle 0, `b1` of cycle 1 (if any), `b2` of cycle 2; `mval` and `pin` likewise from the `MR` and `I/O` cycles |
| `done_k` | **`done_1 = halted`** (a halted core is a one-clock stutter; the spec step on a halted state is the identity); otherwise `k = 3 x n(first byte)` (4.4), computed **on the specification side**; a fault is `done_3` |
| `obs_k` | **mandatory** for every port the core drives to the cut: `uo_out` at `T1`, `T2` and `T3`, the type, `W`, and the `PH` pins (idle encoding included) |
| `Env` | **`READY = 1`** (see below) |
| `K` | **9** |

**Problem F16 and the plan of record.** `K = 9` exceeds the engine's `MAX_REFINE_K = 8`.

* **The limit.** **Ask for 9**, exactly what is needed (Ingot-4 is `K = 2`). Twelve would only be
  justified by wait-state modelling, and 6.5 handles wait states by a separate claim. A raise is a
  VER18 specification change (11.1), an owner sign-off (Q4).
* **Plan of record: the VER18 11.2 opcode-class split.** One `refine` claim per instruction class,
  each its own CNF and certificate, with the coverage obligation (`partition`) of 6.3. Classes
  (named on the specification side): `halted` (K = 1), `fault`, `MOV r,r`, `MOV r,M`, `MOV M,r`,
  `MVI`, `ALU r`, `ALU M`, `ALU imm`, `INR/DCR r`, `INR/DCR M`, `rotate`, `IN`, `OUT`, `JMP/Jcc`,
  `CAL/Ccc/RST`, `RET/Rcc`, `HLT`: about 18 (a class may mix lengths, for example `CAL/Ccc/RST` has 9-clock and 3-clock members; **its `K` is the class maximum**, and `done_k` selects the completion clock per member), under `MAX_CASES = 256`. **The engine support is not
  there**: the `refine.rs` module comment says the 11.2 case split "is **pending**" and `K` is one
  number per claim. So slice I8-21 does two things, the limit raise and the split in the engine,
  and **the per-class `K` is then set by the class** (3, 6 or 9; only classes of 9 clocks need
  the raised limit).
* **Hardness, not just size.** Ingot-4's refinement at `K = 2` (about 5,200 ANDs) used **4,198 of
  the 50,000 conflicts** the budget allows (VER18 12.4.2). The Ingot-8 unrolled miter is up to
  nine copies of a core of about 1,250 cells: **tens of thousands of AND nodes (estimate)**, which
  fits `max_refine_ands <= 2^22`, but node count is not the risk. The risk is **SAT hardness**: the
  miter contains an 8-bit add/subtract and a parity tree, XOR-heavy structures that are known to
  be hard for CDCL, repeated nine times. Mitigations, in order: the class split (each miter then
  contains one ALU operation); a **spike at the start
  of I8-21** that measures the conflicts of the `MOV r,r` and `ADD r` classes before the rest is
  built. If the ALU classes exceed the 50,000-conflict budget, the budget raise is a second owner
  question and must be recorded, not assumed.
* **Solve and candidate budgets.** `MAX_REFINE_SOLVES = 4096` counts witnesses, the proof, the
  first-kill candidates and **one control per compared conjunct** in one claim; 177 abstraction
  bits plus the observed ports per class is far below 4,096. The *mutation sweep* of VER18
  12.4.2 is the larger number: Ingot-4 needed **2,594 edits** for its core; a core several times
  larger, swept once, could exceed 4,096, so **the sweep is sharded per class** (each class's
  cone is smaller). `MAX_CANDIDATES = 256` bounds the control candidates tried per control search
  (VER18 7.2). Neither limit has been measured against an Ingot-8 netlist; both are checked in
  I8-26.

**Wait states.** A refinement under unbounded `READY` patterns has no bound `K`. The plan: the
`refine` claim is made with `Env: READY = 1`, and a separate **`wait-stutter` claim**
(`step-equiv`) shows that a clock with `phase = T3` and `READY = 0` **changes no flop at all**
(every flop of 4.4 item 4: the architectural bits, `IR`, the operand latch, the phase and the
cycle index) **and no bus output**. Control: a mutant that loads `IR` from `ui_in` at `T3` while
`READY = 0` (the state changes when `ui_in` differs). The *composition* of the two into "any
`READY` pattern" is a stuttering argument that this repository **does not machine-check**; it is
recorded as an open item in the receipts and the README. It is covered at the `tested` rung by the
**random-`READY` fuzz with a liveness bound** of ING01 3.7 (the core must never wedge: every
instruction completes within `3 x n + stall` clocks for the stalls injected), restored here as
slice I8-20's acceptance.

**Controls** (mutation of the cone of the `Bad` expression, VER18 12.4.2): every single-gate edit
of the chip-local blocks is caught or shown equivalent; named controls: `MOV M,r` writes the old
`H:L`; a jump taken on the wrong flag polarity; the third fetch cycle dropped for `CAL`; the
return address pushed before the PC increment; `INR M` writes in the read cycle; **halted core
that increments the program counter** (this is the control for the `halted` class: the halted
case is a *refine* case, not an invariant, because "HALTED freezes the state" is a transition
property); **fault that advances the program counter** (breaks the atomic-fault property in the
`fault` class).

**Rung: `checked`** for each claim, at the parameters checked, assuming the TCB items of ING00
3.1 (open); never above.

### 6.6 Composition and the cut

With the memory **cut**, the refinement of 6.5 proves nothing about any program until the cut is
closed. A 16 KiB `ram-model` is about **131,000 state bits, far beyond `MAX_STATE_BITS = 1024`**,
and even the 128-byte `ram-flops` of B3 is the whole budget, so the composition **cannot use the
whole memory**. Parameters instead:

* **A watched-address memory model** (`ram-watch-model`, a small chip-local model in I8-25a):
  state is one **symbolic address** `wa` (14 bits, a free value at reset that never changes), a
  `valid` bit and a `data` byte: 23 bits. Contract: a write bus cycle (`type = 10`, `W = 1`)
  **sampled at the end of `T3` with `READY = 1`** to address `wa` sets `valid` and `data`; a read bus
  cycle to `wa` with `valid` returns `data`, every other read returns a free input. With the
  core's about 197 state bits the composite machine has about 220 state bits, inside the 1,024
  bound.
* **The claim** is a **single-step refinement, `K = 9`, of (core + model) against (ISA step +
  the same model)**: the abstraction is the identity on the 177 architectural bits plus the
  model's 23, and the specification side feeds the *same model* the instruction's
  `mem_we/mem_addr/mem_wdata` and takes `mval` from it. It is inductive, so **no two-instruction
  argument is needed**: whatever earlier instructions did, the model state at the boundary is
  related by `abs`. Because `wa` is free, the claim holds for every address; the step from "one
  watched address" to "all 16 KiB" is an **address-symmetry argument** (the contract is per
  address and the core treats all addresses alike). **That reduction is argued, not
  machine-checked, and carries no rung word; the README says so.** Rung for the refinement
  itself: `checked`. (An earlier draft said "two consecutive instructions", which would need
  `K = 18`, and called the general statement `bounded(2)`, a misuse: VER18 `bounded(N)` means
  bmc(N) clocks from reset.)
* **`port-model`** is not an ING05 brick. **Home: ING05 B4 (`port-latch`, `input-sync`,
  `gpio`) is amended to add `port-model`** (ING04 section 13.2 already lists "`port-latch` and
  `port-model`" together); until that lands, slice I8-25a builds the chip-local version. The
  assumptions are exactly the cited brick claims and the contract ids of 4.2.
* **Controls** (the composition's added value over 6.5 is that **the model's state must agree**:
  a write that lands at the wrong bus point or with the wrong byte leaves a different
  `valid/data` than the specification side). Neither mutant sits on both sides of the miter, so
  both can fail: (a) a core that drives `W` (and the write data) **one T-state late**, so the model,
  which samples at the specified end of `T3`, misses the write; (b) a core whose `INR M` write-back
  stores the *old* value (the model holds `data` = old, the specification side holds `old + 1`).
  A third: a `port-model` that latches `OUT` on port 25 (the oracles drop it, F4). Some of these
  are also visible to the `obs_k` of 6.5; the composition claim is what shows the *model* state
  agrees, which `obs_k` alone does not.

### 6.7 Evidence ids (proposals, ING00 6.3 grammar)

`gate/ingot8/netlist/core` (`netlist-extraction`); `gate/ingot8/truth-table/{alu,rotate,flags,cond,decoder,incr,bus,operands}`
(`exhaustive-truth-table`); `gate/ingot8/drat/{seq,stack,regfile}` (`drat-certificate`);
`gate/ingot8/step-equivalence/{core,halted,wait}` (`one-step-miter`; `halted` and `wait` are the
two **step-equivalence** rows that replaced the old invariant rows 5 and 6);
`gate/ingot8/port-cut/{ram,rom,ports}` (`port-cut-proof`); `gate/ingot8/step-differential/lockstep`;
`gate/ingot8/structural/cpi`; `gate/ingot8/reset/core` and
`gate/ingot8/invariant/{phase,cycle,fault,stack}` (the two **new kinds** of ING00 6.3,
`gate/*/reset/*` and `gate/*/invariant/*`; `invariant` now holds only state predicates);
`gate/ingot8/protocol/bus` (ING01 3.7, a third new kind, pattern `gate/*/protocol/*`). Brick rows
use `gate/brick/<name>/<slug>/<obligation>` (ING00 6.1 amendment). Assumption ids kept or
proposed: `gate.model.is-netlist`, `gate.primitives.correct`, `gate.sequential.ideal-dff`,
`gate.isa-equivalence`, `gate.clocking.bounded-cycles-per-instruction` (replaces
`gate.clocking.one-instruction-per-cycle`, false here, ING00 6.2), `gate.reset.all-state-flops-reset`,
`gate.memory.external-ram-contract`, `gate.memory.external-rom-combinational`, and for the bus
`gate.bus.read-data-sampled-end-of-t3` and `gate.bus.ready-synchronous` (**new**, proposed). The
published contract id is **`contract.ingot8-isa.step`** (VER29 shape, ING00 6.4); it stays open
until a netlist is bound to it by digest (#20812).

---

## 7. The golden corpus

**Where.** `code/specs/data/ingot8/golden/` (the Ingot-4 layout of ING00 4.4):

| Path | Content |
|---|---|
| `census/p000.oct` ... `p092.oct` | **the 93 census sources of section 3, committed as `.oct` fixtures** (extracted by the Appendix A script, then **the 20 `out` programs are rewritten to the Q1 ports**: each uses one port, which becomes 17 or 21, and the original-to-committed port mapping is recorded in its `expect.json`; the other 73 are verbatim; `p079` is the register-pressure case). Each has a `<name>.expect.json`: the **source-level expected result** |
| `programs/O*.oct` | the twelve named programs below, each with `.expect.json` |
| `*.hex` | the compiled image of each program, a committed *input* (plain hex text, decoded and re-encoded canonically by the driver; no packager dependency) |
| `directed/U*.asm` | directed assembly tests for opcodes Oct never emits, with an Ingot-8 assembler (section 5) |

A `gen` and a `check` command in `code/programs/rust/ingot8-golden` (section 8); `check` fails on
any byte of drift and is what `BUILD` runs.

**What "expected" means.** Not "what Route A produced" (Route A is wrong for `out`, statics and
parameters, F4, F5 and F18, so nothing from it is comparable: section 8.4). `expect.json` records
**what the Oct source means**: the **port log** (the ordered list of `(port, value)` writes and
the values read from input ports, with the stimulus), the **final values of the statics**, and
the halt state. It is written by hand from the language definition (OCT00) for each program and,
**where the program uses only `out` and no 8008 intrinsic, cross-checked against the host
profile** (`out` is `print_i64` on the host path today, F1; the value sequence must match). Ports
are normalised to the Q1 rule (default: `out(17, ..)` and `out(21, ..)` are the only encodable
ports; the census sources' ports 0, 1, 3, 8 are renumbered by a documented table in each
`expect.json`, because the *source* semantics are the sequence of values, not the port numbers).

**How it runs: four ways, in lock-step.** The Ingot-8 netlist (HNL simulation with a bus
environment model); the `ingot8-isa` model; **`intel8008-simulator`**; **`intel8008-gatelevel`**.
Agreement is required after every instruction on the architectural state (the model and the
oracles directly; the netlist at instruction boundaries), and **each of the four must reproduce the
source-level port log and final statics**. The bus environment model (ROM and RAM array under the
contract; port latches that reproduce the oracles' F4/F10 behaviour) is the *same* object for the
netlist and the model, so the oracles are the only independent vote on the contract (the ING04
F4/C4 pattern).

| Program | Source idea | Covers (tag) | Notes |
|---|---|---|---|
| O1 `ports-echo` | OCT00 echo: read `in(0)`, write `out(p, v)` forever | `IN`, `OUT`, `JMP`, `loop` | uses only ports the oracles decode (Q1 default) |
| O2 `count` | count 0 to 255, `out` each | counting through `ADD`/`ACI`, `CMP`, `JTZ`, wrap | OCT00 |
| O3 `checksum` | OCT00 8-byte XOR checksum | `XRA`, loop, `static` | the F3 operator and the F5 layout |
| O4 `arith-wrap` | `u8` add and subtract at every boundary (0, 1, 127, 128, 255) | `ADD SUB ADC SBB`, carry, borrow, `CPI` | |
| O5 `bitwise` | `&`, `\|`, `^`, `~` over a table of byte pairs | `ANA ORA XRA XRI`, flags | F3 regression, all four operators |
| O6 `compare` | `==`, `!=`, `<`, `>`, `<=`, `>=` | `CMP`, `JTC JTZ JFZ JFC` | |
| O7 `statics` | read-modify-write of several statics at `0x2000..` | `MOV M,A`, `ADD M`, `MVI H/L`, the memory cut | RAM contract exercised |
| O8 `calls-7` | a chain of 7 nested calls and returns, counting `_start`'s `CAL main` as the first (so `main` plus 6 callees) | `CAL`, `RFC`/`RET`, stack depth | the deepest legal nesting (F17) |
| O9 `multibyte` | 16-bit add via `adc`, `carry()` | `ADC`, `ACI`, `SBB` | needs the I8-07 intrinsics |
| O10 `rotate-parity` | `rlc rrc ral rar`, `parity()` | rotates, `ORA A`, `JFP` | |
| O11 `nested-loops` | `while` inside `loop` with `break` | `JMP`, `JTZ`, flag use | |
| O12 `four-args` | a three- and four-parameter function that also touches a static | register allocation, `MOV`, `H:L` | the **F18 regression** (`H`/`L` as variables and as the memory pointer) |

**Directed tests the compiler cannot produce** (hand assembly, `U*.asm`): every `INR`/`DCR`
operand including `M`; `MVI M`; all eight conditions for jumps, calls and returns, taken and not
taken; every ALU operation with every source including `M` and the immediate forms; `RET`
(`0x3F`) and all 15 aliases; **all eight `RST`s**; both `HLT` encodings; all `IN` ports; the four
`OUT` opcodes; **the overflow of the stack by an 8th nested call and an underflow, pinned as
`OBSERVED:` tests** (ING00 9.5; F12); `H` with bits 7:6 set (address wrap in `M`).

**A constrained-random instruction stream** (ING01 3.7) generated from the `isa-table`: all 193
defined opcodes, legal operands, bounded depth, a fixed seed, run through all four. **A coverage
report** lists, for the corpus plus directed tests plus the stream, which of the 193 first bytes
each program reaches, and **fails if any of the 193 is unreached**. The 63 undefined bytes get
**netlist-versus-model fault tests** (the oracles refuse them; the model and the netlist must
fault atomically).

**Honesty about status.** The four-way run is rung **`tested`** (a finite set of runs, ING00
3.1). Programs that touch an oracle-versus-silicon question are tagged, and the harness reports
`agree`, `oracle-disagreement` or `undefined-faults` rather than a bare pass (ING04 section 3.2
precedent).

---

## 8. The Oct-to-8008 end-to-end driver

### 8.1 What it is

A **Rust** program, `code/programs/rust/ingot8-golden`, with three commands:

```
 ingot8-golden compile <prog.oct> -o <prog.hex>     Oct -> IIR -> Ingot-8 image (Route B only)
 ingot8-golden run     <prog.hex> [--steps N]        four-way lock-step, prints the verdict and the final state
 ingot8-golden gen | check [--dir DIR]               write / verify the committed corpus (ING00 4.4)
```

`compile` is a thin wrapper over `lang_aot::compile_file_to_intel8008_bin` (section 2), extended.
**It takes no direct dependency on any Route A crate** (`compiler-ir`, `ir-to-*`,
`intel-8008-ir-validator` and so on). A *transitive* dependency on `compiler-ir` is unavoidable
today: `lang-aot` reaches it through the LANG106 hybrids (`iir-to-beam` to `ir-to-beam`,
`iir-to-cil-bytecode` to `ir-to-cil-bytecode`), so the old criterion "`cargo tree -i compiler-ir`
shows nothing" **cannot be met until the LANG106 split lands**. The acceptance rule (8.4) is
"no direct Route A dependency", tightened to "no `compiler-ir` in the tree" only if and when
LANG106 removes the hybrids.

### 8.2 What it must do (the work, in order)

1. **8008 profile in `oct-iir-compiler`** (F1). `in`, `out(port, v)`, `adc`, `sbb`, `rlc`, `rrc`,
   `ral`, `rar`, `carry`, `parity` lower to IIR `call_builtin` nodes with 8008 names and the port
   as a compile-time constant (OCT02 sketched `in -> call_builtin "in_byte"`). The existing host
   behaviour (`out` is `print_i64`) stays the **default profile**; the 8008 profile is selected
   explicitly. Recursion and call nesting beyond the 7 free stack slots (counting the `_start` stub's `CAL main`) are refused with a precise error (F17).

   **As built (I8-07).** `OctProfile::{Host, Ingot8}` with
   `compile_source_with_profile`; `lang-aot` exposes
   `compile_oct_source_to_iir_with_profile`. The port is carried **in the builtin name**, not
   as an immediate, because IIR builtin arguments are registers and the port is part of the
   opcode: `in(P)` is `ingot8_in_<P>` (P in 0..=7, no register args, result byte);
   `out(P, v)` is `ingot8_out_<P>` (P in {17, 21} per Q1, one register arg `v`, no result);
   `adc`/`sbb` are `ingot8_adc`/`ingot8_sbb` (two register args); `rlc`, `rrc`, `ral`, `rar` are
   `ingot8_<name>` (one arg); `carry()` is `ingot8_carry` (none, 0/1 result); `parity(a)` is
   `ingot8_parity` (one arg, 0/1 result). A port must be a bare integer literal. Typed
   refusals: `NonConstantPort`, `InPortOutOfRange`, `OutPortNotEncodable`, `RecursiveCall`
   (every function is a root, as in `intel-8008-ir-validator`; calls inside top-level `static`
   initialisers, which cannot occur under the literal rule, would be attributed to `main`), `CallDepthExceeded`, `BodyStaticUnsupported`
   (a `static` inside a function body, which the host silently drops), `BadStaticInitialiser`
   (OCT00: a static's initial value "must be a literal (0-255)", `true`/`false` for `bool`; the type
   checker never looks at initialisers, so initialisers contain no calls), `OutUsedAsValue`,
   `VoidOperand`, `VoidValue` (a void call used as a value at any site: `let`, assignment, `return`,
   argument, condition), `LiteralOutOfRange` (an integer literal over 64 bits), `SourceTooLarge` (over
   64 KiB, before lexing) and `NestingTooDeep`. A `bool` operand to `adc`/`out`/... is legal (OCT00:
   `bool` coerces to `u8`). Both profiles return a typed `Lex` error, not a panic, for a character
   Oct has no token for (`oct-lexer` gained `try_tokenize_oct`).

   **Depth counts the stub.** The 8-level hardware stack keeps the current PC in one slot, leaving 7
   for `CAL`s, and the backend's `_start` stub enters `main` with `CAL main; HLT` (OCT00, OCT01),
   which is the first of them. So `main` may nest at most **6** calls below it (`main -> f1 -> ..
   -> f6` is legal, `-> f7` is `CallDepthExceeded` with depth 8 and a chain that starts at
   `_start`); a function not under `main` is its own root and may nest 7, which is how
   `intel-8008-ir-validator` counts. **The backend slice must therefore enter `main` with `CAL`
   from `_start`** (not `JMP`), or the depth rule here and the validator disagree.

   **Nesting limit.** `NestingTooDeep` is not a bracket count: it is the shared grammar parser's
   own recursion guard (200 grammar rule frames, reported through its structured
   `is_depth_exceeded()` flag). Measured: 20 nested parentheses parse and 21 do not; 185 prefix
   `!`/`~` parse and 186 do not; 62 nested `if` blocks parse and 63 do not. Compile time is
   dominated by the shared parser (about 2 s in a debug build for 64 KiB of `f();`).
2. **`intel8008-backend` grows** (F2, and ING03 H1, which owns the common part): `mov`, the ALU
   operations (including **OR, XOR and NOT**, F3), compares, branches, calls and returns, a `u8`
   register allocator that **does not keep a variable in `H` or `L` across a memory access** (F18)
   and that spills or rejects past the register limit (F6), plus the Oct-specific lowering of the
   builtins above (`OUT` to a port the oracles decode; see F4 and Q1).
3. **Image layout** (F5, #21763): statics assigned from `0x2000` in declaration order, `H:L` loads
   for access, the static-initializer preamble OCT01 specifies, the `_start` stub, `HLT`, ROM
   `0x0000..0x1FFF` and RAM `0x2000..0x3FFF` zero-filled.
4. **Instruction choices per F7:** `RET` as the oracles' `0x3F` (not `RFC` by the carry trick),
   `HLT` as `0xFF`, `OR` as `ORA`, `XOR` as `XRA`, `NOT` as `XRI 0xFF`. The encoder `RET = 0x07`
   and the assembler's `RET` alias are corrected first (#21761, slice I8-06a).

### 8.3 Where it lives

| Piece | Path |
|---|---|
| Oct 8008 profile | `code/packages/rust/oct-iir-compiler` (a profile argument; new `OctProfile`) |
| backend growth | `code/packages/rust/intel8008-backend` (ING03 H1 plus the Oct slices) |
| the AOT entry | `code/packages/rust/lang-aot` (`compile_file_to_intel8008_bin`) |
| the driver, corpus generator and checker | `code/programs/rust/ingot8-golden` |
| the corpus, including the 93 census sources | `code/specs/data/ingot8/golden/` |

### 8.4 Acceptance

* **No direct Route A dependency** (8.1). `cargo tree -p ingot8-golden --depth 1` lists none of
  `compiler-ir`, `ir-to-intel-8008-compiler`, `intel-8008-ir-validator`, `oct-ir-compiler`; the
  LANG106 Phase 0 gate passes.
* **Every golden program compiles, fits** (image at most 16 KiB; ROM part at most 8 KiB; statics
  at most the RAM region) **and its four-way run reproduces the source-level expected result**
  (section 7): the port log and the final statics in `expect.json`, on the ISA model, both
  oracles and (once I8-20) the netlist. `gen` and `check` are byte-stable.
* **No "parity with Route A" criterion.** There is nothing comparable to compare against: 61 of
  the 93 programs have neither `out` nor a static (trivial); all 20 programs that use `out` use
  ports 0, 1, 3 or 8 and are miscompiled by Route A (F4); the 7 programs with a static address do
  not assemble (F5); and the register assignment differs between allocators. An earlier draft's
  "parity with Route A" is replaced by the source-level expectation above.
* **The census test is Rust-only and runs on Route B output.** Slice I8-11 re-takes the opcode
  histogram over the Route B images of the 93 sources and **fails if any emitted first byte is
  not one of the 193 defined opcodes** (so the compiler can never emit a byte the chip faults on),
  and records the byte set for comparison with section 3.3 (families transfer, counts do not).
  It does **not** run Python or Route A (that would break the Rust-only rule and the LANG106
  freeze). **The Route A numbers of section 3 stay a recorded, re-runnable scratch measurement
  (Appendix A), not a CI test.**
* **F3, F4 and F18 are regression tests:** `|`, `^`, `~`; `out` to every port the profile allows;
  a three-parameter function that touches a static.
* **Hostile inputs:** an oversize source, a program larger than ROM, recursion, nesting 8 deep, a
  port outside the allowed set, 7 arguments: each a typed error, never a panic (ING00 G2).

---

## 9. Slice plan

One PR per slice, in dependency order. **Size:** S under a day, M a few days, L a week or more.
**Kind:** H = mechanical (a recipe and a mechanical acceptance test), D = design-heavy. All
slices are **Rust only**; none touches the frozen Python `hardware-vm` or `nibble4-netlist`.
Markers: **[K3]**, **[K4]** and **[Bn]** mean "needs that ING05 slice first" (ING05 section 7).
**ING05 owns every brick slice**; rows I8-12 to I8-16 below are pointers, as ING04 section 13.2
is, and the new ids B12a to B12e and `B-pds` are **proposed amendments to ING05 section 7** to be
made by its owner (they split B12, "XL: 3,500 across 3 PRs", and add the push-down stack). At the
time of writing ING05 records K1a and K1b as implemented; **`brick-models`, `brick-proofs` (K3) and
the sweep harness (K4) are not on `main`**, so every brick-claim slice waits for them. B12 itself
depends on K4, B1a and B3.

### 9.1 Slices

| # | Slice | Acceptance criteria | Size | Kind |
|---|---|---|---|---|
| I8-00 | **This spec** (ING07) plus the ING01 pointers | merged; the owner has answered the owner-marked questions of section 10 or accepted the defaults (met: defaults accepted 2026-12-17, section 10) | S | D |
| I8-01 | **Oracle ledger**: `OBSERVED:` tests pinning F4, F7 to F13 (both oracles side by side, in a test-only location) | every finding has a test that fails if either oracle changes | M | D |
| I8-01b | **Oracle differential fuzz**: `intel8008-simulator` against `intel8008-gatelevel` over all 256 first bytes with state randomisation (section 5) | clean, or new findings recorded in section 3.4 | M | D |
| I8-02 | **Owner decisions** on the owner-marked questions of section 10 (Q1, Q4, Q8, Q10, Q11) | section 3.4 and 10 updated (met: defaults accepted 2026-12-17, recorded in this spec) | S | done |
| I8-03 | **`ISA-ingot8-step-model.md` and the `isa-table` data** (delivered: `code/specs/ISA-ingot8-step-model.md`, `code/specs/data/ingot8/isa-table.tsv`, checked by the test crate `code/packages/rust/ingot8-isa-table-check`): the written contract (state, `step` signature, fault rule, CPI function, `0x3FFF` rule) and the 256-row table | the table matches **both oracles** per byte on **length, mnemonic, register, condition and port fields, memory access and bus-cycle count** (not just length and "implemented"), and the assembler's encoder per mnemonic; reviewed before any I8-04 code | M | D |
| I8-04a | **`ingot8-isa`, model**: `state`, `opcodes`, `step` (own `match`, section 5), `concrete` | unit tests 95%+; the model equals both oracles on all 193 defined bytes with randomised state (full state effect), the 63 undefined tagged | L | D |
| I8-04b | **`ingot8-isa`, symbolic form and `defect` set** | AND count reported; every `defect` caught by the fuzz | M | D |
| I8-04c | **`ingot8-isa` assembler** | its own directed tests: every mnemonic of the 193 assembles to the table's bytes and round-trips through disassembly; hostile text is a typed error (the `U*.asm` files themselves are created by I8-10, which uses this assembler) | S | H |
| I8-05 | **`cpu-lockstep` made chip-generic** (F14): a state type for 8-bit chips (7 registers, stack words, depth, flags, memory digest, port log), old Ingot-4 tuples unchanged. **Shared crate: serialise against other chips** | Ingot-4 and Ingot-G1 lock-step results byte-identical; a planted aliased-RAM bug is caught at its first read-back | M | D |
| I8-06a | **Status: done (#21804): encoder `RET = 0x3F`, assembler `RET = 0x3F` and `OUT` encodable for ports 17 and 21 only, ledger and isa-table pins flipped.** **Encoding fixes before ING03 H1 emits calls and returns**: correct the encoder `RET = 0x07` (it decodes as `RTC`) and the assembler `RET` alias (`= RFC`) (#21761) and decide and fix the `OUT` port encoding (#21760, Q1) | the oracle ledger (I8-01) shows `RET` is `0x3F` everywhere; `OUT 17/21` encode and decode round-trip | S | D |
| I8-06 | **Pointer: ING03 H0 and H1** (the matrix harness; the 8008 backend growing `mov`, arithmetic, compare, branch, call). ING03 owns the common ops | ING03 H1 acceptance met; **starts after I8-06a** | (ING03) | D |
| I8-07 | **Oct 8008 profile** in `oct-iir-compiler` (8.2 item 1): intrinsics to IIR builtins, recursion and depth refusals, host profile unchanged | every intrinsic lowers; host `out` still `print_i64`; the `lang-aot` F1 test now covers both profiles | M | D |
| I8-08a | **Backend: register allocator** with spill or typed rejection (F6) and the **F18 rule** (no variable in `H`/`L` across a memory access) | the O12 corpus program passes; p079 compiles or is rejected with a typed diagnostic | L | D |
| I8-08b | **Backend: image layout** (F5, #21763): statics from `0x2000`, `H:L` addressing, initializer preamble, `_start` stub | the 11 static-declaring census programs assemble and run | M | D |
| I8-08c | **Backend: Oct intrinsics** (`in`, `adc`, `sbb`, rotates, `carry`, `parity`) | O9 and O10 match their source-level result | M | D |
| I8-08d | **Backend: `\|`, `^`, `~`** (`ORA`, `XRA`, `XRI`), `RET = 0x3F`, `HLT = 0xFF` choices (F3, F7) | O5 passes all four operators | S | H |
| I8-08e | **Backend: `out` port rule** (Q1) | out-of-set ports are a typed compile error; O1 passes | S | D |
| I8-09 | **`ingot8-golden`** program: `compile`, `run`, `gen`, `check` (8.1), the three-way runner over the model and the two oracles (the netlist column is added by I8-20). **[I8-04a, I8-05, I8-08*]** | corpus runs three-way and reproduces each program's source-level expectation; `check` fails on drift; no direct Route A dependency | M | D |
| I8-10 | **Golden corpus**: the 93 census `.oct` fixtures with `expect.json`, O1 to O12, the directed `U*.asm` tests, coverage report | every one of the 193 defined first bytes is reached; hostile corpus rejections typed | M | H |
| I8-11 | **Census as a Rust-only test** (8.4) over Route B output; **re-take the histogram when the C0 corpus exists** (ING01 section 6) | emitted set is a subset of the 193; byte set recorded against section 3.3 | S | H |
| I8-12 | **Pointer: ING05 B12a** `alu-slice` and `flags-unit` **[K3, K4, B1a, B3]** | brick claims per ING05 2: the 20-bit ALU `domain: full`, the flags unit full; five sabotages each rejected; twin | L | D |
| I8-13 | **Pointer: ING05 B12b** `rotate-unit` and the condition select **[K3, K4, B3]** | exhaustive, controls rejected | S | H |
| I8-14 | **Pointer: ING05 B12c** `isa-table` and `decode-pla` (generated from the I8-03 data) **[K3, K4, B3, I8-03]** | decoder equals the table on all 256 bytes; the `partition` claim; module name carries the table digest (ING05 2.3) | M | D |
| I8-15a | **Pointer: ING05 B12d** `seq-fsm` and `bus-mux8` (the two bricks only) **[K3, K4, B3]** | `step-equiv` and `comb-equiv` per 6.3; the sequencer's `READY` rule tested | M | D |
| I8-15b | **Bus protocol monitor** and `bus8` contract (ING01 3.4), separate from the bricks **[I8-15a]** | the monitor accepts a reference master and rejects a planted slave (wrong phase, data after `T3`) | M | D |
| I8-16 | **Pointer: ING05 `B-pds`** (new) `pushdown-stack` **[K3, K4, B1b, B3]** | refines the rotating-stack model of F12; the invariant of 6.4 if needed | M | D |
| I8-17a | **`ingot8-netlist`: ALU, flags, rotate blocks** (one PR) | each block equals `ingot8-isa` on random inputs (64 per call) | M | D |
| I8-17b | **`ingot8-netlist`: register file and operand paths** | as above | M | D |
| I8-17c | **`ingot8-netlist`: decoder** from the `isa-table` | equals the table on 256 bytes | M | D |
| I8-17d | **`ingot8-netlist`: sequencer and bus multiplexer** | equals the models | M | D |
| I8-17e | **`ingot8-netlist`: stack and program counter** | equals the rotating-stack model | M | D |
| I8-18 | **`ingot8-netlist` top and `TopCpu`**: the blocks wired, a bus environment model, a simulation that runs a hand-assembled program **[I8-17a to e]** | `U*.asm` programs agree with the model; reset check; the READY and halt behaviours of 4.4 | L | D |
| I8-19 | **`ingot8-oracles`**: the netlist as a `cpu_lockstep::Oracle`, stimulus, mutants **[I8-05, I8-18]** | netlist agrees with the model on the stream; the mutant set is caught within the first affected instruction | M | D |
| I8-20 | **Four-way lock-step** of the full corpus and the random stream, plus the **random-`READY` fuzz with a liveness bound** (6.5) | all programs reproduce their source-level result four ways; no wedge under random stalls; undefined bytes fault atomically | M | H |
| I8-21a | **Engine: raise `MAX_REFINE_K` to 9** (VER18 11.1 amendment, owner sign-off) and a **conflict spike** on the `MOV r,r` and `ADD r` classes (6.5) | amendment merged; Ingot-4's refinement unchanged; the measured conflicts are recorded before I8-24 is scheduled | M | D |
| I8-21b | **Engine: the VER18 11.2 case split** (`refine.rs`: currently pending) with per-class `K` **[I8-21a]** | the `partition` coverage obligation; Ingot-4's claim re-expressed by cases passes | L | D |
| I8-22 | **`ingot8-proofs`, blocks**: the 6.3 table, citing brick claims, with controls and receipts **[I8-17a to e; bricks or re-run]** | `gen` and `check` byte-stable; every control SAT with replay | L | D |
| I8-23 | **Reset and invariants** (6.4) **[I8-18]** | UNSAT with accepted certificates; all controls SAT | M | D |
| I8-24 | **Whole-CPU refinement per class** (6.5) with `READY = 1`, the `halted` and `wait-stutter` claims **[I8-18, I8-21a, I8-21b, I8-23]** | `checked` per class; coverage `partition`; the stuttering gap recorded in the README | L | D |
| I8-25a | **`port-model`** (home: ING05 B4 amendment; chip-local until it lands) and the **watched-address memory model** `ram-watch-model` (6.6) | each equals `block-ram` / the oracle port latches on random streams; controls rejected | M | D |
| I8-25b | **Composition proof** (6.6) **[I8-24, I8-25a, B2 (`rom-cut`), B3 (`sram-port`, `ram-model` contract)]** | `checked`, single step `K = 9`; the all-addresses reduction recorded as argued; assumptions exactly the cited claims and the contract ids; the general step recorded as argued | L | D |
| I8-26 | **Mutation sweep** over every chip-local block, **sharded per class** **[K4, I8-24]** | each mutant caught or shown equivalent under `Env`/`Inv`; `MAX_REFINE_SOLVES` and `MAX_CANDIDATES` measured | M | H |
| I8-27 | **Warrant `ingot8-isa` machine and `contract.ingot8-isa.step`** (VER29) **[#20810 to #20813; I8-24]** | the Warrant machine and the Rust model equal by one miter; the contract published; or **recorded pending** | L | D |
| I8-27b | **First software consumer** (ING01 I8-M4, ING00 M3): the O2 `count` program checked per run **[I8-27, I8-10]** | the run emits a receipt binding the image, the netlist digest and the contract | M | D |
| I8-28 | **Verilog, Verilator lint, Yosys `stat` spike, and the Yosys equivalence vote** (ING01 I8-M5; `hnl-verilog`, #20809) **[I8-18]** | the real cells and flops replace section 4.7; the tile fit is recorded; the vote agrees with the HNL | M | H |
| I8-29 | **FPGA profile**: the block-RAM wrapper, port registers, `input-sync` on `READY` (4.3) **[I8-28, B4]** | the golden corpus runs on the wrapper in simulation | M | H |
| I8-30 | **Tiny Tapeout package** `tt_um_ingot8` with `reset-sync` (ING05 B9) **[I8-28, B9, #21022, Q10]** | passes the template lint, test and harden CI; **submission and payment remain owner actions** | M | H |

### 9.2 Milestones of ING01 section 3.9, mapped

| ING01 milestone | Slices | Note |
|---|---|---|
| **I8-M0** (Route B at parity; histogram measured; chip spec merged) | I8-00, I8-06a, I8-06, I8-07, I8-08a to e, I8-11 | **redefined**: "parity with Route A" is dropped (8.4); the histogram is measured here on Route A (section 3) and re-taken on Route B by I8-11 |
| **I8-M1** (new bricks at G1 to G3) | I8-12 to I8-16 (ING05 B12a to e, `B-pds`) | |
| **I8-M2** (netlist blocks, top, oracles, lock-step) | I8-03, I8-04, I8-05, I8-09, I8-10, I8-17 to I8-20 | |
| **I8-M3** (`checked`: blocks, reset, invariants, refinement with the cut) | I8-21 to I8-26 | |
| **I8-M4** (Warrant machine, contract, first software consumer) | I8-27, I8-27b | |
| **I8-M5** (Verilog, Yosys equivalence vote, Tiny Tapeout package) | I8-28 to I8-30 | |

### 9.3 Dependencies

Two tracks start at once and need no kit: the **oracle and model track** (I8-01, I8-01b, I8-03,
I8-04a to c, then I8-05) and the **encoding fixes** (I8-06a, which must precede ING03 H1's first
call and return; it needs the I8-01 ledger and the Q1 decision of I8-02, but no kit). The **Oct driver track** follows: I8-06 is ING03's, I8-07 runs in parallel;
I8-08a to e need both and the Q1 decision for e; **I8-09 needs I8-04a, I8-05 and I8-08a to e**
(it runs the model through the lock-step runner and compiles through the backend); I8-10 and
I8-11 follow. The **brick track** (I8-12 to I8-16) is ING05's: it waits for K3 and K4 and **for B3
as ING05 requires for B12** (B1a and B1b where marked); I8-14 also waits for I8-03; the five bricks are independent of one another, so two
can be in CI at a time (ING05 7.3 pacing). The **chip track** I8-17a to e needs I8-04a (the model
to compare with); **ordering and rebuild cost:** if a block lands *before* its brick, it is built
with the existing kit builders and must be **re-expressed as a brick instance** when the brick
lands (the ING04 precedent: one extra PR per block, small for the pure-logic blocks, larger for
the stack); the default is therefore to land I8-17 blocks **after** their bricks, except where the
block uses only builders that exist today (incrementer, condition select, operand muxes). I8-18
needs I8-17a to e; I8-19 needs I8-18 and I8-05; I8-20 needs I8-19, I8-10 and I8-09. The **proof
track** needs the netlist: I8-22 needs I8-17a to e (and the bricks, or re-runs the claims
itself); **I8-23 and I8-24 need the assembled top, I8-18** (invariants and refinement are claims
about the whole core); I8-24 also needs I8-21a, I8-21b and I8-23; I8-25b needs I8-24, I8-25a,
**B2 and B3**; I8-26 needs I8-24 and K4; I8-27 needs #20810 to #20813 and I8-24; I8-27b needs I8-27
and I8-10. The **hardware path**: I8-28 needs I8-18; I8-29 needs I8-28 and B4 (`input-sync` in the board wrapper); I8-30 needs I8-28,
B9 and #21022. The collision points are the shared kit and tool crates (`hnl-builder`, `hw-proof`,
`cpu-lockstep`, the brick-claim format): I8-05, I8-21a and I8-21b touch them, so **serialise
those against other chips' slices**; chip crates are free. Quality gates of ING00 section 9 apply
to every slice; a gate not met is recorded **pending**, never skipped. Every slice carries
literate headers, a README, a changelog shard, `/security-review` before the push and `/babysit-pr`
after (CLAUDE.md).

---

## 10. Open questions, with recorded defaults

"Owner?" marks the ones that genuinely need the owner (money, hardware, names, a spec budget).
The owner accepted every recorded default on 2026-12-17 (the "Owner decision" column); an accepted default is still a default, not evidence, and the owner may revisit it by a recorded decision. Rows
marked "default (coordinator)" were decided by the coordinator for this revision and **stay
overridable by the owner**.

| # | Question | Recorded default | Owner? | Owner decision |
|---|---|---|---|---|
| **Q1** | **Oct's `out` ports (F4, #21760).** The oracles' encoding reaches only ports 17 and 21; OCT00 documents 0 to 23 and the assemblers encode the rest as other instructions. | **Follow the oracles.** The Ingot-8 profile accepts `out(PORT, ..)` for `PORT` in `{17, 21}` only and refuses others at compile time with a precise error; the `IN` side keeps 0 to 7. No oracle is edited. | **Owner** (it narrows Oct's documented I/O surface; the alternative is an owner-approved correction of the oracles to the historical `OUT` encoding, a much larger change) | **Default accepted** (owner, 2026-12-17) |
| **Q2** | Ingot-8's subset: **all 193 defined bytes** (`RST` included), 63 undefined fault. | **Yes, default (coordinator)**: no `defined-unimplemented` class. Overridable by the owner (the earlier default was 185 with `RST` left out). | no (overridable) | |
| **Q3** | Behaviour on an undefined byte. | Atomic fault with a visible `FAULT` flop and pin (3.6), an amendment to ING01 3.2's three-outcome rule; not `NOP`, not `HLT`. | no | |
| **Q4** | **Refinement bound (F16).** `K = 9` needs `MAX_REFINE_K` of at least 9. | Raise the constant to **9** with a VER18 amendment (slice I8-21a) and use the 11.2 class split (I8-21b); a budget raise for conflicts only if the I8-21a spike shows the ALU classes need it. | **Owner** (a proof budget is raised only by a recorded specification decision, VER18 11.1) | **Default accepted** (owner, 2026-12-17) |
| **Q5** | Bus: three-clock cycle, split read and write data, phase on `uio`, synchronous `READY` (4.3). | As 4.3. | no | |
| **Q6** | Stack: literal push-down shift register (`pushdown-stack`) or the kit `stack` ring plus a `PC` register. | The shift register: identity abstraction, bit-exact with the oracles (F12). | no | |
| **Q7** | Which `HLT` and `RET` bytes does the compiler emit. | `HLT = 0xFF` (the assembler's; both oracles accept `0x76` too) and `RET = 0x3F` (the oracles' own); the chip implements all of them. | no | |
| **Q8** | Memory and silicon: everything external (default) or a 128-byte on-die RAM window. | **All external**; the on-die window is Ingot-8M. Tile count estimated at 2 (range 1.5 to 3), to be replaced by the Yosys figure (I8-28). | **Owner** (it costs money: tiles and a shuttle) | **Default accepted** (owner, 2026-12-17) |
| **Q9** | An instruction crossing `0x3FFF` (F13). | The netlist and model wrap; corpus excluded; recorded as `OBSERVED:`. | no | |
| **Q10** | **Name and trademark** of "Ingot-8" and the `tt_um_ingot8` metadata. | Cleared **before I8-30**; no public page or `info.yaml` uses the name before that (ING00 section 1 item 4). | **Owner** | **Default accepted** (owner, 2026-12-17). Web screen done 2026-12-17 (ING00 section 1 item 4): no live class-9 "INGOT" mark found; the owner will rename on any conflict; a direct register search before I8-30 remains an owner action |
| **Q11** | **Demo board and memory device.** The Tiny Tapeout profile assumes a board that emulates the cut (an RP2040 or FPGA). | The ING04 P3 arrangement; the owner names the board and owns the pin wiring. | **Owner** (hardware) | **Default accepted** (owner, 2026-12-17) (the board itself is still to be named by the owner) |
| **Q12** | When is the subset frozen? | **Frozen at the 193 oracle-defined bytes, default (coordinator)**: the Oct corpus never forces a change because every defined byte is already in. The subset gate of 8.4 fails if the compiler ever emits an undefined byte; the C0 corpus, when it exists, only re-checks that. Overridable by the owner. | no (overridable) | |
| **Q13** | Split ING05 B12 into B12a to B12e and add `B-pds` for `pushdown-stack`; add `port-model` to B4. | Yes; a proposed amendment to ING05 section 7 and its catalogue (4.4), to be made by the ING05 owner. | no (coordination) | |
| **Q14** | Spec number: ING07, because ING04 and ING05 reserve ING06 for the Level 2 bus spec. | ING07. | no | |
| **Q15** | `READY` protocol: synchronous sampling (4.3), with a board-side `input-sync` for asynchronous sources. | As 4.3 (`gate.bus.ready-synchronous`). | no | |

---

## 11. Non-goals

* No claim above `checked`; no `proved`. Hardware is `checked` at best (ING00 3.1).
* No equivalence with the historical part, no timing, no electrical or pinout claim.
* No interrupts, no DMA, no self-modifying-code guarantee beyond the memory contract. (`RST` the
  *instruction* is implemented; the interrupt *entry* is not.)
* No on-die memory in the default profile (Q8); no UART, timer or GPIO (Ingot-8M, ING01 section 5).
* No change to `intel8008-simulator` or `intel8008-gatelevel` as part of the netlist work; any
  correction is a separate, owner-approved PR (ING00 section 8).
* No use of the Python `hardware-vm`, `nibble4-netlist` or any new dependent of `compiler-ir`.
* No Tiny Tapeout submission, payment or trademark clearance (owner actions).

---

## Appendix A. Reproducing the measurement

Run from a throwaway directory **outside the repository**; nothing here is committed. `$REPO` is
the repository root. The measurement runs the **all-Python Route A** (primary) and the **Rust port of
its back half** (comparison) over the same 93 programs, then feeds both sets of images through the
same Rust sweep and simulator run.

**1. Extract the Oct sources** (`extract.py`; `python3 -I extract.py <out-dir>` from
`$REPO/code/packages/python`; `<out-dir>` is where the `.oct` files, then the `.ir`, `.asm` and
`.hex` files, go):

```python
import ast, sys, os, glob
out = sys.argv[1]
srcs = {}
for f in sorted(glob.glob('oct-ir-compiler/tests/*.py')):
    t = ast.parse(open(f).read())
    for n in ast.walk(t):
        if isinstance(n, ast.Constant) and isinstance(n.value, str) and 'fn main' in n.value:
            srcs.setdefault(n.value, f)
for i, s in enumerate(srcs):
    open(os.path.join(out, f"p{i:03d}.oct"), "w").write(s)
print(len(srcs), "distinct sources")
```

**2. Python Route A, end to end** (`route.py`; `PYTHONPATH` is the `src` directory of each of
`test-bootstrap graph directed-graph grammar-tools lexer parser state-machine oct-lexer oct-parser
type-checker-protocol oct-type-checker compiler-ir oct-ir-compiler intel-8008-ir-validator
ir-to-intel-8008-compiler intel-8008-assembler intel8008-simulator interpreter-ir ir-optimizer
codegen-core` under `$REPO/code/packages/python`; run `python3 route.py <out-dir>`):

```python
# Oct -> IR text (.ir) -> Python Route A back half: asm (.asm), image (.hex). One file per program.
import sys, glob, os
from oct_parser import parse_oct
from oct_type_checker import check_oct
from oct_ir_compiler import compile_oct, INTEL_8008_IO
from compiler_ir import print_ir
from ir_to_intel_8008_compiler import IrToIntel8008Compiler
from intel_8008_assembler import assemble
d = sys.argv[1]; ok = rej = asmfail = 0
for f in sorted(glob.glob(d + "/*.oct")):
    b = f[:-4]; n = os.path.basename(b)
    r = check_oct(parse_oct(open(f).read())); assert r.ok, n
    prog = compile_oct(r.typed_ast, INTEL_8008_IO).program
    open(b + ".ir", "w").write(print_ir(prog))
    try:
        asm = IrToIntel8008Compiler().compile(prog)
    except Exception as e:
        rej += 1; print("PY_CODEGEN_REJECT", n, str(e).replace("\n", " ")[:120]); continue
    asm_raw = asm
    addr = 0x2000                      # the assembler has no data layout (finding F5): place statics from 0x2000
    for dd in prog.data:
        asm = asm.replace(f"hi({dd.label})", str((addr >> 8) & 0x3F)).replace(f"lo({dd.label})", str(addr & 0xFF))
        addr += dd.size
    open(b + ".asm", "w").write(asm)
    try:
        img = assemble(asm)
    except Exception as e:
        asmfail += 1; print("PY_ASM_FAIL", n, type(e).__name__, str(e)[:100]); continue
    open(b + ".hex", "w").write(img.hex()); ok += 1
print("python-route: assembled", ok, "codegen-rejected", rej, "asm-fail", asmfail)
```

Output:

```text
PY_CODEGEN_REJECT p079 [register_count] [register_count] Program uses 12 distinct virtual registers but Intel 8008 supports ...
python-route: assembled 92 codegen-rejected 1 asm-fail 0
```

Without the static patch in `route.py`, the same run prints seven `PY_ASM_FAIL` lines
(`p014 p015 p070 p071 p072 p073 p077`, `Undefined label in 'hi(X)'`): finding F5.

**3. The Rust census tool** (`Cargo.toml` with its own empty `[workspace]`; `src/main.rs` below).
Build with `unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS JDK_JAVA_OPTIONS`, a private `CARGO_TARGET_DIR`,
`RUSTUP_TOOLCHAIN=1.100`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`; run
`cargo run --offline -q -- <out-dir> hex` (the Python images) and `cargo run --offline -q --
<out-dir> ir` (the Rust back-half port).

Cargo does not expand environment variables in `path =`, so replace the literal `$REPO` with the
absolute path of your checkout before building, for example
`sed -i "s#\$REPO#$(git -C /path/to/coding-adventures rev-parse --show-toplevel)#g" Cargo.toml`.

```toml
[package]
name = "ing8-measure"
version = "0.0.0"
edition = "2021"

[dependencies]
compiler-ir = { path = "$REPO/code/packages/rust/compiler-ir" }
ir-to-intel-8008-compiler = { path = "$REPO/code/packages/rust/ir-to-intel-8008-compiler" }
intel-8008-assembler = { path = "$REPO/code/packages/rust/intel-8008-assembler" }
coding-adventures-intel8008-simulator = { path = "$REPO/code/packages/rust/intel8008-simulator" }

[workspace]
```

```rust
// ing8-measure <dir> <mode>
//   mode "ir"  : <name>.ir  -> Rust codegen -> Rust assembler (the Rust port of the back half)
//   mode "hex" : <name>.hex (image from the all-Python Route A) + <name>.asm (its assembly, for mnemonic counts)
// Either way: static sweep and dynamic run on intel8008-simulator.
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

fn count_mnemonics(asm: &str, asm_mn: &mut BTreeMap<String, usize>) {
    for l in asm.lines() {
        let t = l.trim();
        if t.is_empty() || t.ends_with(':') || t.starts_with(';') || t.starts_with("ORG") { continue }
        *asm_mn.entry(t.split_whitespace().next().unwrap().to_string()).or_default() += 1;
        if t.starts_with("OUT") || t.starts_with("IN ") {
            *asm_mn.entry(format!("[{}]", t.split_whitespace().collect::<Vec<_>>().join(" "))).or_default() += 1;
        }
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("usage: ing8-measure <dir> <ir|hex>");
    let mode = std::env::args().nth(2).expect("mode ir|hex");
    let ext = if mode == "hex" { "hex" } else { "ir" };
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == ext)).collect();
    files.sort();
    let (mut ok, mut rejected, mut asm_fail, mut sweep_bad) = (0, 0, 0, 0);
    let (mut stat, mut progs, mut dynamic) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut asm_mn: BTreeMap<String, usize> = BTreeMap::new();
    let (mut total, mut biggest) = (0usize, 0usize);
    let (mut halted, mut limit, mut run_err) = (0, 0, 0);
    for f in &files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let bytes: Vec<u8> = if mode == "hex" {
            let h = std::fs::read_to_string(f).unwrap();
            let asm = std::fs::read_to_string(f.with_extension("asm")).unwrap();
            count_mnemonics(&asm, &mut asm_mn);
            (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect()
        } else {
            let prog = compiler_ir::parse_ir(&std::fs::read_to_string(f).unwrap()).expect("IR parse");
            let mut asm = match ir_to_intel_8008_compiler::IrToIntel8008Compiler.compile(&prog) {
                Ok(a) => a,
                Err(e) => { rejected += 1; println!("CODEGEN_REJECT {name} {:?}", e.iter().map(|x| x.rule).collect::<Vec<_>>()); continue }
            };
            for l in asm.lines().filter(|l| l.contains("unsupported opcode")) { println!("UNSUPPORTED {name}: {}", l.trim()); }
            let mut addr = 0x2000usize;
            for d in &prog.data {
                asm = asm.replace(&format!("hi({})", d.label), &((addr >> 8) & 0x3F).to_string())
                         .replace(&format!("lo({})", d.label), &(addr & 0xFF).to_string());
                addr += d.size;
            }
            count_mnemonics(&asm, &mut asm_mn);
            match intel_8008_assembler::assemble(&asm) {
                Ok(b) => b,
                Err(e) => { asm_fail += 1; println!("ASM_FAIL {name} {}", e.0); continue }
            }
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

**Output, Python Route A** (`... -- <out-dir> hex`; lines quoted in section 3):

```text
files 92 ok 92 codegen-rejected 0 asm-fail 0 sweep-bad 0
image bytes total 2590 max 108
runs halted 178 step-limit 6 err 0
distinct opcode bytes: static 51 dynamic 51
defined first bytes per the simulator length rule: 193
undefined (63): 04 0c 14 1c 24 2c 34 3c c0 c1 c2 c3 c5 c6 c7 c8 c9 ca cb cd ce cf d0 d1 d2 d3 d5 d6 d7 d8 d9 da db dd de df e0 e1 e2 e3 e5 e6 e7 e8 e9 ea eb ed ee ef f0 f1 f2 f3 f5 f6 f7 f8 f9 fa fb fd fe
```

**Output, Rust back-half port** (`... -- <out-dir> ir`):

```text
UNSUPPORTED p023: ; unsupported opcode: OR
UNSUPPORTED p024: ; unsupported opcode: XOR
UNSUPPORTED p025: ; unsupported opcode: NOT
UNSUPPORTED p076: ; unsupported opcode: XOR
CODEGEN_REJECT p079 ["register_count", "register_count", "register_count", "register_count", "register_count", "register_count"]
files 93 ok 92 codegen-rejected 1 asm-fail 0 sweep-bad 0
image bytes total 2577 max 108
runs halted 178 step-limit 6 err 0
distinct opcode bytes: static 47 dynamic 47
defined first bytes per the simulator length rule: 193
undefined (63): 04 0c 14 1c 24 2c 34 3c c0 c1 c2 c3 c5 c6 c7 c8 c9 ca cb cd ce cf d0 d1 d2 d3 d5 d6 d7 d8 d9 da db dd de df e0 e1 e2 e3 e5 e6 e7 e8 e9 ea eb ed ee ef f0 f1 f2 f3 f5 f6 f7 f8 f9 fa fb fd fe
```

The per-mnemonic and per-byte tables of section 3.3 are the remainder of the `hex` output. The
four bytes the port cannot produce (`0xab 0xac 0xb3 0xec`) and the counts that differ
(`0x4f`, `0x7a`) are the full difference between the two runs (`diff` of the byte tables).

**4. The F18 test** (scratch; Python route with the static patch). Source `q4.oct`:

```text
static S: u8 = 0;
fn f(a: u8, b: u8, c: u8) -> u8 {
    S = a;
    return c;
}
fn main() {
    S = f(1, 2, 7);
}
```

Driver `q.py` (same `PYTHONPATH`; `python3 q.py q4.oct`):

```python
import sys
from oct_parser import parse_oct
from oct_type_checker import check_oct
from oct_ir_compiler import compile_oct, INTEL_8008_IO
from compiler_ir import print_ir
from ir_to_intel_8008_compiler import IrToIntel8008Compiler
from intel_8008_assembler import assemble
from intel8008_simulator import Intel8008Simulator
r = check_oct(parse_oct(open(sys.argv[1]).read())); assert r.ok
prog = compile_oct(r.typed_ast, INTEL_8008_IO).program
try: asm = IrToIntel8008Compiler().compile(prog)
except Exception as e: print("REJECT", str(e)[:200]); sys.exit()
a=0x2000
for d in prog.data:
    asm = asm.replace(f"hi({d.label})", str((a>>8)&0x3F)).replace(f"lo({d.label})", str(a&0xFF)); a+=d.size
print(asm)
sim = Intel8008Simulator(); sim.run(assemble(asm))
print("S@0x2000 =", sim.memory[0x2000], " expected 7 (S = f(1,2,7) = c)")
```

Result: `S@0x2000 = 32` where the source means 7. The Python validator's own message for a program
with three locals plus a static is `register_count` (7 virtual registers), which is why only a
function *parameter* can reach `v4`/`v5`.

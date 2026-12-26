# LANG110 — Target manifests

Status: draft. Lands after LANG107 (#22867) and LANG108 (#22889) merge. Tracking issue #23027.

**Status:** Draft 2, 2026-12-26. Not accepted.
**Lands:** as a separate spec, after LANG108 (#22889) merges (owner decision, 2026-12-25). It is not an amendment to LANG108.
**Class:** validation work, allowed under the #22579 pause (owner decision, 2026-12-25).
**Extends:** LANG83 "Backend contract"; LANG108 "Column tables" and "Typed refusals"; LANG107 "Two stages" and "Everything is a typed error"; ING01 sections 6.2 and 6.5.
**Carries:** one amendment to LANG107 §2.11 (section 10).
**Number:** LANG110. #22579 lists LANG109 for a warehoused branch.

## 1. The rule

> "Every chip or backend should declare its capabilities, and the refusal should be based on that." (owner, 2026-12-25)

- **TM1.** Every target that `lang-aot` or a driver can name has exactly one target manifest.
- **TM2.** Every refusal of the form "this target cannot do X" MUST name one capability id that the manifest excludes, or a limit of the manifest that was exceeded. No other list of what a target cannot do may exist. One fact has one id.
- **TM3.** A refusal happens before the first effect whenever the portable module's text is enough to decide it.
- **TM4.** A target is never more capable than its manifest says, and a manifest never claims what the target does not do. Section 8 tests both.
- **TM5 (LANG108 HL16).** A target in the engine swap set (`vm`, `jit`) MAY exclude a `stable` op or feature only as `WhyNot::OpenWork { issue }`. The count of such entries only shrinks. Its other exclusions are `experimental` features and published limits.

Not in scope: the OS capabilities of `required_capabilities.json`, the LANG28 runtime permissions, and Board VM.

An analogy: a manifest is the label on a lift, "8 persons, 630 kg". The door checks the label before the lift moves. Nobody finds the limit by overloading it.

## 2. Words

This spec always says **target manifest**. LANG108's **module manifest** is different: it is the header of a serialised module and says what the module needs.

| Term | Meaning |
|---|---|
| backend manifest | what a lowering crate can lower |
| chip profile | what one chip, or one reference machine, physically has |
| target manifest | the backend manifest, narrowed by a chip profile if there is one |
| target | a name such as `wasm` or `ingot8`; LANG108 calls it a column |
| capability id | a stable, kebab-case name, such as `no-ports` |

## 3. The manifest

The types live in `interpreter-ir/src/target.rs`, beside `OpSupport`. The sketch is not a final API.

```rust
pub struct BackendManifest {              // a const in each backend crate
    pub name: &'static str,
    pub ops: Ops,                         // registry ops
    pub unregistered: Ops,                // ops not yet in STANDARD_OPS (M3)
    pub features: FeatureSet,             // LANG108 feature tags
    pub types: TypeRules,                 // a default TypeSet, and narrower sets per op family
    pub recursion: Recursion,             // None < SelfOnly < Any
    pub entry: EntryShape,                // Any, or a fixed signature
    pub backward_branches: bool,
    pub mask_depth: Bound,                // nesting of data-dependent conditions
    pub needs_static_types: bool,
    pub ports: Option<PortLowering>,      // how this backend can lower ports
    pub limits: Limits,
    pub runtime_refusal: RefusalChannel,  // section 5.3
}

pub enum Ops {
    Table(&'static [(&'static str, OpSupport)]),   // every op declared exactly once
    Only(&'static [&'static str]),                 // all others refused, NotYetLowered
}
pub enum OpSupport { Lowered, Refused(WhyNot) }
pub enum WhyNot {                          // why the backend does not lower it
    NotYetLowered,
    NoHostFacility,                        // the host or ISA has nothing to lower it to
    Unsound { issue: u32 },                // it would compile, but wrongly
    OpenWork { issue: u32 },               // TM5
}

pub enum Bound { NotApplicable, Max(u64), HostBounded { probed_to: u64 } }
pub struct Limits {
    pub params: Bound, pub functions: Bound, pub data_bytes: Bound, pub call_depth: Bound,
    pub int_dyn_bits: Bound,
    pub code_bytes: Bound, pub registers_per_fn: Bound, pub frame_bytes: Bound,
    pub branch_range: Bound, pub compiler_budget: Bound,
}

pub struct PortLowering {
    pub kind: LoweringKind,                // NativeIo | MemoryMapped
    pub addressable: PortRanges,           // input, output, ram_output
    pub widths: &'static [u8],
}
pub struct ChipPorts { pub present: PortRanges, pub width: u8, pub base: Option<u64> }

pub struct TargetManifest { /* private fields */ }   // what the checker and the backend receive
```

Rules:

- **M1.** No `Default`. A new field breaks every manifest at compile time.
- **M2.** `Ops::Table` keeps the `check_op_support_table` completeness test. `Ops::Only` is the short form for backends that lower little, such as those with only `const` and `ret`. Refusing by default is the safe direction.
- **M3.** Ops not yet in the registry (control flow, calls, memory, heap) are listed in `unregistered`. When #22812 registers them, their rows move to `ops` and `unregistered` is deleted. A fact is never in both.
- **M4.** `OpSupport::Refused` carries a typed `WhyNot`, not free text. `WhyNot` says why; it is not a refusal. `RefusalReason` (section 6) is defined once and is the refusal.
- **M5.** Closures, objects, unwinding and the other LANG108 tags are declared only in `features`. There is no second boolean for them. An op whose feature is excluded MUST NOT be `Lowered`. Until the registry rows carry `feature`, `target.rs` holds the mapping in one function.
- **M6.** There is no `None` limit. `NotApplicable` means the thing cannot exist on this target. `HostBounded` means the host sets the real limit, and the manifest claims `probed_to`. For items with a ceiling in LANG107 "Ceilings", `probed_to` is that ceiling.

### 3.1 Where the facts live

| Facts | Source of truth |
|---|---|
| lowering facts | Rust `const` in the backend crate |
| chip facts | Rust `const ChipProfile` in the thin chip crate (ING01 section 6.2) |
| Ingot-4 instruction set | `ingot4-isa/src/opcodes.rs` (`decode`): the implemented set is every byte it decodes. No second table is written |
| Ingot-8 instruction set | `code/specs/data/ingot8/isa-table.tsv`, through its typed reader |
| Ingot-G1 instruction set | `ingotg1-isa` |

Each number in a chip profile is tied by a test to the constant in that chip's simulator or netlist. There is no `target.tsv` and no generator until something other than Rust reads these facts.

This differs from ING01 section 4.4, which proposes one `isa-table` crate. No such crate exists. If it is built, it replaces the sources above, one chip at a time.

## 4. Capability ids

One id per fact. The code (section 6) is a function of the id alone.

| Area | Ids | Class |
|---|---|---|
| ops and types | `unsupported-op` (ops and builtins), `unsupported-type`, `operand-form` (for example "shift by a constant only"), `static-types` | source |
| features | `no-feature-<tag>` for each LANG108 tag other than `Core` | source |
| calls | `no-recursion` (names the cycle), `params`, `functions` | source |
| shape | `entry-shape`, `backward-branch`, `mask-depth` | source |
| data | `data-bytes` (declared static data) | source |
| ports | `no-ports`, `port-selector`, `port-width` | source |
| depth | `call-depth` | source when the call graph is acyclic, else run time |
| image | `code-bytes`, `registers`, `frame-bytes`, `branch-range`, `compiler-budget` | image |
| values | `int-dyn-bits` | run time |
| module | `newer-registry` | source |

**One refusal per cause.** For one instruction the checker reports the first of: feature, ports, op, type, operand form. A port use (`io_in`, or two-operand `io_out`; the one-operand form is print, #22959) is judged only by `ports`.

`static-types`: on a target with `needs_static_types`, a register typed `any` is refused. A target whose own lowering makes `any` concrete sets it to false. LANG107 already makes `any` lowered-only, so this covers the time until front ends stop emitting it.

## 5. How refusals derive from the manifest

### 5.1 The stage: portable IIR

**The target manifest describes portable IIR.** It says which portable programs the target accepts. A target's lowering passes are part of the target.

```rust
/// In interpreter-ir. Pure; never panics; deterministic order; capped.
pub fn check_target(module: &IIRModule, target: &TargetManifest) -> Result<(), TargetRefusals>;
```

- **C1.** `lang-aot` resolves the `--emit` name to a target manifest and calls `check_target` on the portable module before any column lowering. The function that prepares a module for a target takes `&TargetManifest`, so a new pipeline cannot skip it.
- **C2.** `check_target` replaces the body of `check_module_for` and all of `check_ports_for`.
- **C3.** It walks every instruction, including unreachable ones, and builds the call graph.
- **C4.** `Lowered(column)` verification does **not** re-check the target manifest. It checks that the lowered module is well formed, ceilings included (LANG107 V01 to V25). Lowered IIR holds runtime calls and lowered-only ops that a portable-level table does not describe.
- **C5.** The signature takes `&IIRModule`, permanently. It does not wait for `verify()` (#22812). Where both run, verifier errors are reported first, and `check_target` is not run on a module that fails them.
- **C6.** `check_target` returns `TargetRefusals`, never `VerifyError`. A malformed module is a `VerifyError`; a good module the target cannot take is a `TargetRefusal`.
- **C7.** An engine calls `check_target` with its own manifest and returns `Ending::Refused`.

### 5.2 Three classes of limit

| Class | Who decides | How |
|---|---|---|
| source | `check_target` | from the module's text. A backend MUST NOT issue a refusal for a source-class id. If it meets such an input anyway, that is an internal-invariant error (the checker was skipped or is wrong) |
| image | the backend, after encoding | only through `refuse_measured` |
| run time | the running artifact or engine | section 5.3 |

```rust
pub enum ImageLimit { CodeBytes, Registers, FrameBytes, BranchRange, CompilerBudget }  // closed
pub enum Need { Exactly(u64), DidNotFit }   // DidNotFit: a bounded search found no answer

impl TargetManifest {
    pub fn refuse_measured(&self, limit: ImageLimit, need: Need, at: Location)
        -> Result<TargetRefusal, InternalError>;
}
```

`refuse_measured` **checks the manifest**. It returns a refusal only if:

- the bound is `NotApplicable`; or
- `need` is `Exactly(n)` and `n` is greater than `Max` or `probed_to`; or
- `need` is `DidNotFit` and the bound is `Max`.

Otherwise it returns an internal-invariant error. So a backend cannot pass an op it merely does not like through this door: `ImageLimit` has no op in it.

`TargetRefusal` has private fields. Its only makers are `check_target`, `refuse_measured` and the run-time channel. Backend enums replace `UnsupportedOp(String)` with `Refused(TargetRefusal)` for image limits, and with an internal-invariant variant for the rest. Errors that are bugs (malformed CIR, undefined variable) are unchanged.

### 5.3 Run-time refusals

As LANG107 does for traps:

- Through `IirEngine`, the result is `Ending::Refused { reason: RefusalReason }`. Nothing is written to the `Host`.
- A compiled artifact prints the line `refused: target.<name>.<id>` on stderr through its column's LANG83 channel, or uses the JVM or CLR exception message, the BEAM atom or the Wasm trap id. It is not a trap and MUST NOT be reported as one. The ledger's parser for that channel reads it as the refusal and removes the line from program output.
- A target with no text channel names another in its manifest (`RefusalChannel`), and the chip spec defines it. A target with no run-time class limit declares `NotNeeded`. No current chip target has one.

### 5.4 The image gate is a backstop

ING01 section 6.5 decodes the finished image against the chip's instruction set. That stays. Because section 7.1 removes ops the chip cannot run before lowering, **a byte outside the set is a compiler bug**: the gate returns an internal-invariant error naming the instruction and the IIR op. It is not a user refusal and has no capability id.

## 6. Typed errors

```rust
pub enum RefusalReason {                       // defined once, in interpreter-ir
    Excluded { id: CapabilityId, detail: Detail },
    LimitExceeded { id: CapabilityId, need: Need, max: u64 },
    NewerRegistry { module: u32, build: u32 },
}
pub enum Detail {
    Op(Name), Type { got: Type, allowed: TypeSet }, Cycle(CycleNames /* at most 16 */),
    Port { selector: i64, max: u8 }, Absent,
}
pub struct TargetRefusal { /* private: target, reason: RefusalReason, at: Option<Location> */ }
```

- **One code, from the id alone.** `CapabilityId::code()` is the only source. There is no per-backend or per-language code.
- **The layer, and LANG107.** Refusing a target is the first step of lowering for it, so the code belongs to the `LowerError` layer: `IIR-L<nnn>`, registered in LANG107's one code table. Each back end's `LowerError`, and `lang-aot`'s error, wraps the shared value in a `Refused` / `Target` variant. This needs **no change** to LANG107 E1, E4 or E8. It is the smaller option than adding a new letter. (If `LinkError` wants `L`, it takes another letter.)
- **Crossing `IirEngine` (E8).** Only `RefusalReason` crosses, in `Ending::Refused`. It holds no location and no layer code; it is engine-neutral data. The `L` code and `Location` stay at the composition root.
- **The text.** `Display` shows `target.<name>.<id>` first, as NIB00 N12 and N18 require, then two plain sentences (LANG107 E3): "target.ingot4.no-ports: `main` writes to a port (`io_out`, instruction 4), but ingot4 has no I/O ports. Build port programs for a target whose manifest lists ports." `target.<name>.no-ports` does not change.
- **Newer registry.** `newer-registry` is raised by the reader of a serialised module once LANG108's module manifest records `registry_version`.
- **Heddle.** HED00's target-type ids (E20, E21, E22, E30, E31, E32, E33, E35) are not stored. Where Heddle shows one, it is a pure function of the capability id on `ingot-g1`: E20 `code-bytes`, E21 `registers`, E22 `compiler-budget`, E30 `entry-shape`, E31 `backward-branch`, E32 `unsupported-op`, E33 `unsupported-type`, E35 `operand-form`. Malformed labels and unassigned values (parts of E31, and E34) are module validity, not capability.
- Tests assert on the reason or code, never on `Display` text.

## 7. Chip profiles

### 7.1 Instruction-set facts narrow IIR ops

A chip lists machine opcodes; a manifest lists IIR ops. The backend holds the mapping, so it publishes it:

```rust
pub trait LoweringOpcodes {
    /// Every machine mnemonic the lowering of `op` at `ty` may emit on `isa`.
    /// None: it cannot lower it on this instruction set.
    fn opcodes(&self, op: &str, ty: Type, isa: &IsaSet) -> Option<&'static [&'static str]>;
    /// Prologue, spill, halt and other code not owned by one op.
    fn frame_opcodes(&self, isa: &IsaSet) -> &'static [&'static str];
}
```

A backend implements it when it gets its first chip profile (`intel4004-backend`, `intel8008-backend`, the G1 backend). Narrowing keeps an (op, type) pair only if its opcodes are all implemented by the chip. A test decodes every probe image and requires that each byte is in the published set, so the table cannot understate.

### 7.2 `narrow`

```rust
pub fn narrow(name: &'static str, backend: &BackendManifest, chip: &ChipProfile,
              lowering: &dyn LoweringOpcodes) -> Result<TargetManifest, ProfileError>;
```

`TargetManifest` has private fields. It is built only by `TargetManifest::from_backend` (targets with no chip, such as `wasm`) or by `narrow`. A chip target therefore cannot be written by hand, and a profile cannot widen. The backend receives the effective manifest and takes its limits from it, not from its own constants.

| Field | Effective value |
|---|---|
| `ops`, `unregistered` | the backend's, and each (op, type) also passes 7.1; `Refused` wins |
| `features` | intersection |
| `types` | for each op family: (backend's set for it, or its default) ∩ (chip's set for it, or its default) |
| `recursion` | the lower of `None < SelfOnly < Any` |
| `entry` | if either is `Any`, the other; if both fixed, they must be equal, else `ProfileError` |
| `backward_branches` | AND |
| `mask_depth` and every limit | `NotApplicable` wins; two `Max` give the smaller; `Max` beats `HostBounded`; two `HostBounded` give the smaller `probed_to` |
| `needs_static_types` | OR |
| `ports` | present only if the backend has a `PortLowering` **and** the chip has `ChipPorts`; each range is addressable ∩ present; the chip's width must be in the backend's widths, else no ports; `MemoryMapped` needs the chip's `base` |
| `runtime_refusal` | the chip's |

### 7.3 Targets

A bare family emit is a target too. Its hardware numbers live in a **reference-machine profile**, not in the backend manifest.

| Target | Backend | Profile (confirm each value from the chip spec and simulator) |
|---|---|---|
| `intel4004` | intel4004-backend | MCS-4 reference: 320 nibbles data RAM, 4 KiB ROM, call depth 3, recursion none, ports 0-15 in and out and RAM out 0-3, 4 bits |
| `ingot4` | intel4004-backend | the 21 opcodes of `ingot4-isa`, no data RAM, no ports, recursion none |
| `ingot8` | intel8008-backend | isa-table, 16 KiB, call depth 7; ports as ING07 and #23021 decide |
| `ingot-g1` | G1 backend | 16 code bytes, 4 registers, 8-bit types, no calls, no backward branches, mask depth 1, entry `(x: u8, y: u8, frame: u8) -> u8` |

A GPU needs no special structure: its limits are the generic ones plus entry shape and control flow. Lane count is a lowering detail of its backend and refuses nothing.

## 8. Conformance test

`lang-aot/tests/target_conformance.rs` extends `op_conformance.rs`, whose `refused_ops_are_rejected_at_compile_time` already checks both the checker and the compile entry point.

- **T1. Probes are generated.** For every registry op (and every unregistered op) and every scalar type the op's operand rules admit, the harness builds the smallest module using that pair. For each capability id that is not an op, there is at least one probe. An exhaustive `match` on `CapabilityId` and the registry makes a missing probe fail.
- **T2 (claimed).** Each claimed pair passes `check_target`, compiles through the public entry point, and, where a simulator or toolchain exists, runs with the expected result (#22983). For a chip target, the decoded image uses only published and implemented opcodes.
- **T3 (excluded).** Each excluded pair is refused by the public entry point with that id.
- **T4 (no hidden acceptance).** The excluded probe is also given to the backend's own entry point, bypassing the checker. For a CIR backend the harness first runs `aot_core::infer::infer_types` and `aot_specialise`, as the drivers do. The backend MUST return an error and no image. Entries marked `Unsound { issue }` are exempt and counted: the backend does compile them, wrongly. **T4 is interim**: once backend entry points require a checked input type, the type replaces it.
- **T5 (limits).** `Max(n)`: `n` accepted, `n + 1` refused. `HostBounded`: `probed_to` accepted. `NotApplicable`: any use refused. Where the size depends on code generation (JVM method size, arm64 frame), probe clearly inside and clearly outside, and unit-test `refuse_measured` at the edge. Run-time limits run on the engine or simulator and check the channel of 5.3.
- **T6 (narrowing).** Every chip target is built by `narrow`, and its manifest is a subset of its backend's.
- **T7 (negative controls).** Each of these MUST turn the harness red: (a) an over-claim; (b) an under-claim; (c) a limit claimed one too high; (d) a limit claimed one too low; (e) a widening profile, built through a test-only constructor, since `narrow` cannot produce one.
- A failure of T2 to T5 is fixed in the backend or the manifest. There is no skip list. A missing toolchain is a reported `not-run`.
- These are per-package tests of `lang-aot`; no new repo-wide CI check (#22579).

The image gate of 5.4 is tested separately with a corrupted image.

## 9. Migration

| Today | Becomes |
|---|---|
| nine `OP_SUPPORT` tables | `ops`; each `Refused(&str)` becomes `Refused(WhyNot)` |
| `UNSUPPORTED_OPS` in wasm, jvm, clr, beam | `ops`, `unregistered`, `features`; lists deleted |
| `SUPPORTED_OPS` in `iir-to-llvm` | same |
| `CALL_BUILTIN_SUPPORTED_NAMES`, native `V1_BUILTINS`, LLVM `SUPPORTED_BUILTINS` | the builtin rows of `ops`; the lists are derived from them |
| `CONDITIONALLY_SUPPORTED_OPS` (jvm), `SUPPORTED_REF_TYPES` (wasm) | `types` and `features` |
| beam float deny entries | `types` without `F64` |
| label, local, constant-pool, atom, page and bytecode caps | `limits` where a program can reach them; internal safety caps stay private |
| x86-64 `TooManyParams` | `limits.params` |
| x86-64 argument-count limit reported as `UnsupportedOp` | `limits.params` |
| aarch64 `TooManyParams`, `FrameTooLarge`, global slot 4,095 | `limits.params`, `limits.frame_bytes`, `limits.data_bytes` |
| 4004 `OutOfRam`, `OutOfRegisters` | `data_bytes`, `registers` |
| 4004 and 8008 `ImmediateOutOfRange` | `unsupported-type` |
| 8008 validator constants (RAM 8,191; depth 7; 6 registers; immediate 255) | `intel8008` and `ingot8` manifests, before LANG106 deletes the validator |
| `check_ports_for`, `PORT_TARGET`, x86-64 port refusal | `ports` |
| GPU00 validator rules, HED00 target refusals | `ingot-g1` manifest |
| runtime-symbol, arity, reserved-name and string-ceiling checks | **stay**: module validity, not capability |

Exporting a manifest adds an `interpreter-ir` dependency to the chip backend crates, which today depend on `jit-core`, `vm-core` and `aot-core` only. Their BUILD files change with it.

## 10. Amendment to LANG107 §2.11

The PR that lands LANG110 carries this text.

**Replace** the `Lowered(column)` row of the stage table:

> | `Lowered(column)` | after that column's lowering, before anything consumes the column IIR | V01 to V25 with `lowered_only` forms allowed, plus the column's op-support, feature, type and limit tables |

**with:**

> | `Lowered(column)` | after that column's lowering, before anything consumes the column IIR | V01 to V25 with `lowered_only` forms allowed |

**and add** after the table:

> **The column's tables are checked on portable IIR, not here.** A column's target manifest (LANG110) describes which `Portable` modules it accepts. `check_target` applies it before column lowering, and returns `TargetRefusals`, which is not a `VerifyError`. A consumer that has a `VerifiedModule<Portable>` MUST run `verify_portable` first and `check_target` second. `Lowered(column)` checks only that the lowered module is well formed, including the ceilings of §2.10. A limit that can be measured only on the encoded image, or only at run time, is reported as LANG110 sections 5.2 and 5.3 say.

## 11. Follow-up note: LANG108

After LANG108 merges, a small follow-up PR rewords its delivery slice 8:

> | 8 | Module manifest (serialised header, with `registry_version` and `features`) and the newer-registry refusal. The op, type and limit tables, the target manifest and `RefusalReason` are defined by LANG110; "Column tables" and "Typed refusals" describe them and LANG110 is normative | blocked: #22812 |

The same PR adds "see LANG110" under "Column tables" and "Typed refusals". This spec refers to LANG108 and LANG107 by heading name, because their section numbers may move before they merge.

## 12. Slices and decisions

The issue drafts hold the slices. Order: spec; types and checker; conformance harness; typed `WhyNot`; chip driver, entry-order fix, manifests by family; managed then native manifests; retire `String` refusals and add `--describe-target`. Port and chip-target slices follow the pause status of their own feature issues; the Nib port issues are exempt.

Settled: the class of work and the landing order (owner, 2026-12-25). Positions taken: do not wait for `verify()`; check the whole module; bare `intel4004` is a target with a reference-machine profile; the 4004 has `Recursion::None`; `vm`, `jit`, `twig-vm` and the #22854 tiny bytecode use the same manifest type, under TM5. The oracle has no manifest.

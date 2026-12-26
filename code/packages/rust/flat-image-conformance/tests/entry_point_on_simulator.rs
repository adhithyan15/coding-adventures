//! # A flat image starts executing in `main` (#23023)
//!
//! A flat `.bin` has no symbol table and no loader: the CPU starts at byte 0.
//! Twig places `main` LAST, so concatenating functions in declaration order
//! made the image start inside the first helper:
//!
//! ```text
//!   (define (f) 7) 42
//!
//!   before:  0: f    -> returns 7   <- the CPU starts here
//!            n: main -> returns 42     never reached
//!   after:   0: main -> returns 42  <- the CPU starts here
//!            n: f    -> returns 7
//! ```
//!
//! Each test compiles through the production `compile_file_to_*_bin` entry
//! point, runs the bytes on the repository's simulator for that machine, and
//! expects `main`'s value.  The helper returns a DIFFERENT value, so running
//! it instead cannot pass.

use std::path::Path;

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use lang_aot::*;

type CompileFn = fn(&Path, &Path, Language) -> Result<(), LangAotError>;

/// One helper returning 7, then `main` returning 42.
const TWO_FUNCTIONS: &str = "(define (f) 7) 42";

/// The same shape within a 4-bit machine's constants.
const NIBBLE_FUNCTIONS: &str = "(define (f) 7) 9";

fn image(source: &str, compile: CompileFn) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("p.twig");
    let out = dir.path().join("p.bin");
    std::fs::write(&src, source).expect("write source");
    compile(&src, &out, Language::Twig).expect("lowering");
    std::fs::read(&out).expect("read image")
}

const ALL_FLAT_TARGETS: [FlatTarget; 14] = [
    FlatTarget::Intel4004,
    FlatTarget::Intel8008,
    FlatTarget::Intel8080,
    FlatTarget::Intel8051,
    FlatTarget::Intel8086,
    FlatTarget::Z80,
    FlatTarget::Mos6502,
    FlatTarget::M68000,
    FlatTarget::MipsR2000,
    FlatTarget::SparcV8,
    FlatTarget::Arm1,
    FlatTarget::Armv7,
    FlatTarget::Ge225,
    FlatTarget::Ibm704,
];

/// The image begins with exactly the code `main` alone would produce.
fn assert_main_is_first(compile: CompileFn) {
    let main_alone = image("42", compile);
    let both = image(TWO_FUNCTIONS, compile);
    assert!(both.len() > main_alone.len(), "the helper is still emitted");
    assert_eq!(&both[..main_alone.len()], &main_alone[..], "main at byte 0");
}

#[test]
fn intel8008_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_intel8008_bin);
    let mut sim = coding_adventures_intel8008_simulator::Simulator::new();
    sim.run(&bytes, 64).expect("runs");
    assert!(sim.halted());
    assert_eq!(sim.a(), 42);
}

#[test]
fn armv7_starts_in_main() {
    use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet};
    let bytes = image(TWO_FUNCTIONS, compile_file_to_armv7_bin);
    // The unmodified image: `main`'s return is the simulator's halt.  With
    // `BX LR` it branched to LR = 0 and restarted `main` for ever (#23041).
    let mut sim = Arm7TdmiSimulator::new();
    sim.load(&bytes, 0, InstructionSet::Arm).expect("loads");
    for _ in 0..64 {
        sim.step().expect("runs");
        if sim.state().halted {
            break;
        }
    }
    assert!(sim.state().halted);
    assert_eq!(sim.read_register(0).unwrap(), 42);
}

#[test]
fn arm1_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_arm1_bin);
    let mut cpu = arm1_simulator::ARM1::new(4096);
    cpu.load_program(&bytes, 0);
    cpu.run(64);
    assert!(cpu.halted());
    assert_eq!(cpu.read_register(0), 42);
}

#[test]
fn mos6502_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_mos6502_bin);
    let mut sim = mos6502_simulator::Mos6502Simulator::new(65536);
    sim.load_program(&bytes).unwrap();
    assert!(sim.run_loaded_with_limit(64).unwrap().halted);
    assert_eq!(sim.a, 42);
}

#[test]
fn m68000_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_m68k_bin);
    let mut sim = m68k_simulator::M68kSimulator::new(65536);
    sim.run(&bytes);
    assert!(sim.halted);
    assert_eq!(sim.d[0], 42);
}

#[test]
fn mips_r2000_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_mips_r2000_bin);
    let mut sim = mips_r2000_simulator::MipsR2000Simulator::new(65536);
    sim.load_program(&bytes);
    // The unmodified image: `ADDIU $v0` then `SYSCALL`.  With `JR $ra` it
    // jumped to $ra = 0 and restarted `main` for ever (#23041).
    let result = sim.run_loaded_with_limit(64);
    assert!(result.halted);
    assert_eq!(result.steps, 2);
    assert_eq!(sim.regs.read(2), 42);
}

#[test]
fn z80_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_z80_bin);
    let mut sim = z80_simulator::Z80Simulator::new(65536);
    sim.load_program(&bytes).unwrap();
    assert!(sim.run_loaded_with_limit(64).unwrap().halted);
    assert_eq!(sim.regs.a, 42);
}

#[test]
fn intel8051_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_intel8051_bin);
    let mut sim = intel8051_simulator::Intel8051Simulator::new();
    sim.load_program(&bytes, 0);
    assert!(sim.run_loaded_with_limit(64).halted);
    assert_eq!(sim.acc(), 42);
}

#[test]
fn intel8086_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_intel8086_bin);
    let mut sim = intel8086_simulator::Intel8086Simulator::new(65536);
    sim.load_program(&bytes);
    assert!(sim.run_loaded_with_limit(64).halted);
    assert_eq!(sim.ax & 0xFF, 42);
}

#[test]
fn intel8080_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_intel8080_bin);
    let mut sim = intel8080_simulator::Intel8080Simulator::new(65536);
    sim.load_program(&bytes).unwrap();
    assert!(sim.run_loaded_with_limit(64).unwrap().halted);
    assert_eq!(sim.regs.a, 42);
}

#[test]
fn sparc_v8_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_sparc_v8_bin);
    let mut sim = sparc_v8_simulator::SparcV8Simulator::new(65536);
    sim.load_program(&bytes);
    assert!(sim.run_loaded_with_limit(64).halted);
    assert_eq!(sim.regs.read(8), 42);
}

/// Run a 4004 image until it halts, at most `steps` instructions.  Returns the
/// simulator and the mnemonic of every instruction executed, so that a test can
/// count side effects even when the program never stops.
fn run_4004(bytes: &[u8], steps: usize) -> (intel4004_simulator::Intel4004Simulator, Vec<String>) {
    let mut sim = intel4004_simulator::Intel4004Simulator::new(4096);
    sim.load_program(bytes).expect("fits ROM");
    let mut executed = Vec::new();
    while !sim.halted && executed.len() < steps {
        executed.push(sim.step().expect("runs").mnemonic);
    }
    (sim, executed)
}

/// The 4004 is a 4-bit machine, so its constants stop at 15.
#[test]
fn intel4004_starts_in_main() {
    let bytes = image(NIBBLE_FUNCTIONS, compile_file_to_intel4004_bin);
    let (sim, _) = run_4004(&bytes, 64);
    assert!(sim.halted);
    assert_eq!(sim.accumulator, 9);
}

/// Returning from `main` halts; it does not restart `main` (#23041).
///
/// ```text
///   main:  counter = counter + 1 ; return        (RAM starts at 0)
///   f:     spill = 7             ; return        (never called)
///
///   return = JUN 0x000:  main, main, main, ...   counter 1, 2, 3, ...
///   return = HLT:        main, stop              counter 1
/// ```
///
/// The increment is read-modify-write, so a second run of `main` shows in RAM
/// as well as in the instruction trace.  `f` is laid out right after `main`, so
/// its cell also shows that execution does not fall through into it.
///
/// The back end lowers no port writes (`WMP`, `WRR`), so RAM is the only side
/// effect a compiled program can have.
#[test]
fn intel4004_return_from_main_halts_after_one_ram_write() {
    let ins = |op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str| {
        IIRInstr::new(op, dest.map(str::to_string), srcs, ty)
    };
    let var = |name: &str| Operand::Var(name.into());
    // Declared first, so `counter` is RAM character 1 and `spill` is 0.
    let helper = vec![
        ins("const", Some("v"), vec![Operand::Int(7)], "u4"),
        ins("global_store", None, vec![var("spill"), var("v")], "u4"),
        ins("ret", None, vec![var("v")], "u4"),
    ];
    let main = vec![
        ins("global_load", Some("old"), vec![var("counter")], "u4"),
        ins("const", Some("one"), vec![Operand::Int(1)], "u4"),
        ins("add", Some("new"), vec![var("old"), var("one")], "u4"),
        ins("global_store", None, vec![var("counter"), var("new")], "u4"),
        ins("ret_void", None, vec![], "void"),
    ];
    let mut module = IIRModule::new("once", "test");
    for (name, body) in [("f", helper), ("main", main)] {
        module
            .functions
            .push(IIRFunction::new(name, vec![], "u4", body));
    }
    module.entry_point = Some("main".into());
    let bytes = lower_iir_to_flat_image(&module, FlatTarget::Intel4004)
        .expect("lowering")
        .bytes;

    let (mut sim, executed) = run_4004(&bytes, 256);
    let writes = executed.iter().filter(|m| *m == "WRM").count();
    assert_eq!(writes, 1, "RAM is written exactly once");
    assert!(sim.halted, "main's return stops the CPU");
    assert_eq!(sim.ram[0][0][1], 1, "counter was incremented once");
    assert_eq!(sim.ram[0][0][0], 0, "the helper after main never ran");
    assert!(sim.step().is_err(), "a halted CPU executes nothing more");
}

#[test]
fn ibm704_starts_in_main() {
    let bytes = image(TWO_FUNCTIONS, compile_file_to_ibm704_bin);
    let state = ibm704_simulator::IBM704Simulator::new()
        .execute(&bytes, 64)
        .expect("runs and halts")
        .final_state;
    assert!(state.halted);
    assert_eq!(state.accumulator_magnitude, 42);
}

/// Load an RV32I image at address 0 and run it with nothing else set up: no
/// return trampoline, every register zero.  `riscv_backend::run_binary` is
/// deliberately not used here, because the trampoline it appends is what hid
/// #23054.
fn load_rv32i(bytes: &[u8]) -> riscv_simulator::RiscVSimulator {
    let mut sim = riscv_simulator::RiscVSimulator::new(65536);
    sim.load_program(bytes);
    sim
}

/// RV32I calls `main` from a stub at byte 0, so `main` is the first function
/// after the stub and execution still reaches it first.
#[test]
fn rv32i_starts_in_main() {
    let stub = riscv_backend::ENTRY_STUB_BYTES;
    let main_alone = image("42", compile_file_to_riscv32_bin);
    let bytes = image(TWO_FUNCTIONS, compile_file_to_riscv32_bin);
    assert!(bytes.len() > main_alone.len(), "the helper is still emitted");
    assert!(main_alone.len() > stub);
    // `main`'s prologue is `addi sp` and then a `lui`/`addi` pair holding the
    // address where the image ends, for its stack guard (#23340).  The pair
    // differs with the image's length; every other word must not.
    let guard_constant = stub + 4..stub + 12;
    assert_eq!(&bytes[..guard_constant.start], &main_alone[..guard_constant.start], "stub, then main");
    assert_eq!(
        &bytes[guard_constant.end..main_alone.len()],
        &main_alone[guard_constant.end..],
        "main's body"
    );

    let mut sim = load_rv32i(&bytes);
    assert!(sim.run_loaded_with_limit(64).halted);
    assert_eq!(sim.regs.read(10), 42);
}

/// Run a Nib program with one `static counter: u8 = 0` as a plain image and
/// return the simulator plus every value the counter's memory word took.
///
/// The back end appends module globals after the code, one 8-byte slot each,
/// so the only global is the last 8 bytes of the image.  Watching that word
/// after every instruction counts the writes even if the program never stops:
///
/// ```text
///   main halts:     0 -> 1                       history [1]
///   main restarts:  0 -> 1 -> 0 -> 1 -> ...      history [1, 0, 1, ...]
///                        (the static is re-seeded on every run)
/// ```
fn run_rv32i_counter(source: &str) -> (riscv_simulator::RiscVSimulator, Vec<u32>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("p.nib");
    let out = dir.path().join("p.bin");
    std::fs::write(&src, source).expect("write source");
    compile_file_to_riscv32_bin(&src, &out, Language::Nib).expect("lowering");
    let bytes = std::fs::read(&out).expect("read image");

    let counter = bytes.len() - 8;
    let mut sim = load_rv32i(&bytes);
    let mut history = Vec::new();
    let mut last = sim.mem.read_word(counter);
    for _ in 0..256 {
        if sim.halted {
            break;
        }
        sim.step();
        let now = sim.mem.read_word(counter);
        if now != last {
            history.push(now);
            last = now;
        }
    }
    (sim, history)
}

/// The halt is the stub's `ecall`, before the closing self-loop.
fn assert_halted_in_the_stub(sim: &riscv_simulator::RiscVSimulator) {
    assert!(sim.halted, "returning from main stops the CPU");
    assert_eq!(sim.pc as usize, riscv_backend::ENTRY_STUB_BYTES - 8);
}

/// Returning from `main` halts; it does not restart `main` (#23054).
#[test]
fn rv32i_return_from_main_halts_after_one_memory_write() {
    let (sim, history) = run_rv32i_counter(
        "static counter: u8 = 0; \
         fn main() -> u8 { counter = counter + 1; return counter; }\n",
    );
    assert_eq!(history, [1], "memory is written exactly once");
    assert_halted_in_the_stub(&sim);
    assert_eq!(sim.regs.read(10), 1);
}

/// A helper still returns to its caller with a real `ret`: `main` goes on
/// after the call, adds 40, and only its own return ends the program.  `main`
/// saves `ra` on the stack here, so this also needs the stub's `sp`.
#[test]
fn rv32i_helper_returns_to_main_and_main_halts() {
    let (sim, history) = run_rv32i_counter(
        "static counter: u8 = 0; \
         fn bump() -> u8 { counter = counter + 1; return counter; } \
         fn main() -> u8 { return 40 + bump(); }\n",
    );
    assert_eq!(history, [1], "memory is written exactly once");
    assert_halted_in_the_stub(&sim);
    assert_eq!(sim.regs.read(10), 41);
}

/// `ge225-simulator` cannot run `ge225-encoder` output (a recorded gap in
/// `iir-sim-targets.json`), so only the layout is checked.
#[test]
fn ge225_places_main_first() {
    assert_main_is_first(compile_file_to_ge225_bin);
}

/// Every flat target reports the entry at offset 0, whatever the declaration
/// order, and still emits the helper after it.
#[test]
fn every_flat_target_reports_the_entry_at_offset_zero() {
    let module = compile_source_to_iir(Language::Twig, NIBBLE_FUNCTIONS, "p").expect("frontend");
    let declared: Vec<&str> = module.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        declared,
        ["f", "main"],
        "the premise: `main` is declared last"
    );
    for target in ALL_FLAT_TARGETS {
        let image = lower_iir_to_flat_image(&module, target).expect("lowering");
        assert_eq!(image.entry_offset, 0, "{target:?}");
        assert_eq!(
            image.function_offsets[0],
            ("main".to_string(), 0),
            "{target:?}"
        );
        assert_eq!(image.function_offsets[1].0, "f", "{target:?}");
        assert!(image.function_offsets[1].1 > 0, "{target:?}");
    }
}

/// Without an entry function, any order would start somewhere arbitrary.
#[test]
fn several_functions_and_no_entry_is_refused() {
    let mut module = compile_source_to_iir(Language::Twig, TWO_FUNCTIONS, "p").expect("frontend");
    module.entry_point = None;
    for function in &mut module.functions {
        function.name = format!("not_{}", function.name);
    }
    for target in ALL_FLAT_TARGETS {
        assert_missing_entry(&module, target, "main");
    }
}

/// LANG107 V02: an `entry_point` that is set must name a function, even when
/// there is only one function to choose, and even if that one is `main`.
#[test]
fn a_set_entry_point_that_names_no_function_is_refused() {
    let mut module = compile_source_to_iir(Language::Twig, "9", "p").expect("frontend");
    assert_eq!(module.functions.len(), 1, "the premise: a single function");
    module.entry_point = Some("absent".into());
    for target in ALL_FLAT_TARGETS {
        assert_missing_entry(&module, target, "absent");
    }
}

/// With `entry_point` unset, a lone function is the only place to start.
#[test]
fn a_single_function_needs_no_entry_point() {
    let mut module = compile_source_to_iir(Language::Twig, "9", "p").expect("frontend");
    module.entry_point = None;
    module.functions[0].name = "only".into();
    let image = lower_iir_to_flat_image(&module, FlatTarget::Intel8008).expect("lowering");
    assert_eq!(image.function_offsets, [("only".to_string(), 0)]);
}

fn assert_missing_entry(module: &IIRModule, target: FlatTarget, expected: &str) {
    match lower_iir_to_flat_image(module, target) {
        Err(LangAotError::MissingEntryPoint { name }) => assert_eq!(name, expected, "{target:?}"),
        other => panic!("{target:?}: expected a missing entry point, got {other:?}"),
    }
}

/// The Z80's `JP nn` is absolute and counts from the start of the function, so
/// `main`'s branches are only right when `main` is at byte 0.  Twig's `if`
/// does not lower here yet, so the module is written as IIR, in Twig's order:
/// helper first, `main` last.
#[test]
fn z80_and_intel8086_branches_in_main_land_after_a_helper() {
    let ins = |op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str| {
        IIRInstr::new(op, dest.map(str::to_string), srcs, ty)
    };
    let var = |name: &str| Operand::Var(name.into());
    let ret_const = |value: i64| {
        [
            ins("const", Some("v"), vec![Operand::Int(value)], "u8"),
            ins("ret", None, vec![var("v")], "u8"),
        ]
    };
    let mut body = vec![
        ins("const", Some("c"), vec![Operand::Bool(true)], "bool"),
        ins("jmp_if_true", None, vec![var("c"), var("yes")], "void"),
    ];
    body.extend(ret_const(9));
    body.push(ins("label", None, vec![var("yes")], "void"));
    body.extend(ret_const(42));

    let mut module = IIRModule::new("branch", "test");
    let helper = ret_const(7).to_vec();
    module
        .functions
        .push(IIRFunction::new("f", vec![], "u8", helper));
    module
        .functions
        .push(IIRFunction::new("main", vec![], "u8", body));
    module.entry_point = Some("main".into());

    let bytes = lower_iir_to_flat_image(&module, FlatTarget::Z80)
        .unwrap()
        .bytes;
    let mut sim = z80_simulator::Z80Simulator::new(65536);
    sim.load_program(&bytes).unwrap();
    assert!(sim.run_loaded_with_limit(200).unwrap().halted);
    assert_eq!(sim.regs.a, 42);

    let bytes = lower_iir_to_flat_image(&module, FlatTarget::Intel8086)
        .unwrap()
        .bytes;
    let mut sim = intel8086_simulator::Intel8086Simulator::new(65536);
    sim.load_program(&bytes);
    assert!(sim.run_loaded_with_limit(200).halted);
    assert_eq!(sim.ax & 0xFF, 42);
}

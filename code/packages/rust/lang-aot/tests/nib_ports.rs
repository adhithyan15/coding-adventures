//! NIB00 N18 end to end (#22963): Nib source, through `lang-aot
//! --emit=intel4004`, executed on `intel4004-simulator`.
//!
//! Every program is run twice: by the Nib reference interpreter
//! (`nib-semantics`, which shares no code with any compiler) and as a 4004
//! image.  The two port event logs must be identical.
//!
//! The programs are unrolled by hand because the Nib 4004 code generator is
//! straight-line only (no `for` or `if` yet, #21446).

use intel4004_simulator::Intel4004Simulator;
use lang_aot::{compile_file_to_intel4004_bin, LangAotError, Language};
use nib_semantics::{PortEvent, DEFAULT_FUEL};
use std::path::PathBuf;

fn write_source(source: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let src = dir.path().join("program.nib");
    std::fs::write(&src, source).expect("write source");
    (dir, src)
}

fn image(source: &str) -> Result<Vec<u8>, LangAotError> {
    let (dir, src) = write_source(source);
    let bin = dir.path().join("program.bin");
    compile_file_to_intel4004_bin(&src, &bin, Language::Nib)?;
    Ok(std::fs::read(bin).expect("read image"))
}

/// Run an image until it reaches its halt loop (a `JUN` to itself), logging
/// the port instructions.  The port number is read from `R0`, the high nibble
/// of the last `SRC` address, the way the hardware decodes it.
fn simulate(image: &[u8]) -> Vec<PortEvent> {
    let mut sim = Intel4004Simulator::new(4096);
    sim.load_program(image).expect("load image");
    let mut log = Vec::new();
    for _ in 0..10_000 {
        let pc = sim.pc;
        if image[pc] & 0xF0 == 0x40
            && usize::from(image[pc] & 0x0F) << 8 | usize::from(image[pc + 1]) == pc
        {
            return log;
        }
        let trace = sim.step().expect("step");
        let select = sim.registers[0];
        match trace.mnemonic.as_str() {
            "WRR" => log.push(PortEvent::RomWrite {
                port: select,
                value: trace.accumulator_before,
            }),
            // RAM output ports are numbered bank * 4 + chip; `SRC` carries the
            // chip in the top two bits.
            "WMP" => log.push(PortEvent::RamWrite {
                port: sim.ram_bank as u8 * 4 + (select >> 2),
                value: trace.accumulator_before,
            }),
            "RDR" => log.push(PortEvent::Read {
                port: select,
                value: trace.accumulator_after,
            }),
            _ => {}
        }
    }
    panic!("the image never reached its halt loop");
}

/// The reference interpreter's log, and the simulator's, for one program.
fn both(source: &str) -> (Vec<PortEvent>, Vec<PortEvent>) {
    let program = nib_semantics::check(source).expect("a valid Nib program");
    let (_, oracle) = nib_semantics::run_with_ports(&program, DEFAULT_FUEL);
    let machine = simulate(&image(source).expect("compiles for the 4004"));
    (oracle, machine)
}

fn rom(port: u8, value: u8) -> PortEvent {
    PortEvent::RomWrite { port, value }
}

#[test]
fn blink_toggles_the_rom_port() {
    let step = "port_write(0, 1); port_write(0, 0); ";
    let (oracle, machine) = both(&format!("fn main() {{ {} }}", step.repeat(8)));
    let want: Vec<PortEvent> = (0..8).flat_map(|_| [rom(0, 1), rom(0, 0)]).collect();
    assert_eq!(machine, want);
    assert_eq!(oracle, want);
}

/// A decimal digit counting 0 to 9 and wrapping to 0.  Twelve steps would
/// need far more than sixteen registers without register reuse.
#[test]
fn a_bcd_counter_counts_through_all_ten_digits() {
    let step = "count = count +% 1; port_write(0, count); ";
    let source = format!(
        "fn main() {{ let count: u4 = 0; port_write(0, count); {} count = 0; \
         port_write(0, count); }}",
        step.repeat(9)
    );
    let (oracle, machine) = both(&source);
    let want: Vec<PortEvent> = (0..10).chain([0]).map(|d| rom(0, d)).collect();
    assert_eq!(machine, want);
    assert_eq!(oracle, want);
}

/// A `static` counter: RAM selection (`DCL`, `SRC`) is interleaved with port
/// selection, on both kinds of port.
#[test]
fn a_static_counter_drives_both_kinds_of_port() {
    let step = "count = count +% 1; port_write(3, count); ram_port_write(2, count); ";
    let source = format!("static count: u4 = 4; fn main() {{ {} }}", step.repeat(3));
    let (oracle, machine) = both(&source);
    let want: Vec<PortEvent> = [5, 6, 7]
        .into_iter()
        .flat_map(|v| [rom(3, v), PortEvent::RamWrite { port: 2, value: v }])
        .collect();
    assert_eq!(machine, want);
    assert_eq!(oracle, want);
}

/// The button demo as far as the simulator can take it: `RDR` returns what
/// `WRR` last wrote (there are no input pins, #22964).
#[test]
fn a_port_read_returns_the_latch_and_can_be_echoed() {
    let (oracle, machine) = both(
        "fn main() { ram_port_write(1, port_read(2)); port_write(2, 7); \
         let b: u4 = port_read(2); ram_port_write(1, b); port_read(2); \
         port_write(2, port_read(2) +% b); }",
    );
    let ram = |value| PortEvent::RamWrite { port: 1, value };
    let read = |value| PortEvent::Read { port: 2, value };
    let want = vec![
        read(0),
        ram(0),
        rom(2, 7),
        read(7),
        ram(7),
        read(7),
        read(7),
        rom(2, 14),
    ];
    assert_eq!(machine, want);
    assert_eq!(oracle, want);
}

/// The NIB00 N18 worked example.
#[test]
fn the_specification_example_gives_its_stated_log() {
    let (oracle, machine) = both(
        "fn main() { let count: u4 = 0; port_write(0, count); count = count +% 1; \
         ram_port_write(1, count); port_write(0, port_read(0) +% count); }",
    );
    let want = vec![
        rom(0, 0),
        PortEvent::RamWrite { port: 1, value: 1 },
        PortEvent::Read { port: 0, value: 0 },
        rom(0, 1),
    ];
    assert_eq!(machine, want);
    assert_eq!(oracle, want);
}

/// A helper declared before `main` must not become the entry point of a port
/// image, and the image must halt in place so effects happen once.
#[test]
fn a_port_image_starts_in_main_and_halts_in_place() {
    let bytes = image("fn unused() { port_write(0, 9); } fn main() { port_write(0, 2); }")
        .expect("compiles");
    assert_eq!(simulate(&bytes), vec![rom(0, 2)]);
    let halt = bytes.len() - 2;
    assert_eq!(bytes[halt..], [0x40 | (halt >> 8) as u8, halt as u8]);
}

/// The current code generator has no control flow or calls: a looping port
/// program is refused, not miscompiled.
#[test]
fn loops_and_calls_are_still_refused_for_the_4004() {
    for source in [
        "fn main() { for i: u4 in 0..3 { port_write(0, i); } }",
        "fn blink() { port_write(0, 1); } fn main() { blink(); }",
    ] {
        match image(source) {
            Err(LangAotError::Intel4004BackendError(m)) => {
                assert!(m.contains("unsupported op"), "{m}")
            }
            other => panic!("expected a 4004 refusal for {source}, got {other:?}"),
        }
    }
}

/// Every other `--emit` target refuses with `target.<name>.no-ports`.
#[test]
fn targets_without_ports_refuse_by_name() {
    type Emit = fn(&std::path::Path, &std::path::Path, Language) -> Result<(), LangAotError>;
    let targets: [(&str, Emit); 17] = [
        ("llvm", |s, o, l| lang_aot::compile_file_to_llvm_ir(s, o, l)),
        ("wasm", |s, o, l| lang_aot::compile_file_to_wasm(s, o, l)),
        ("jvm", |s, o, l| lang_aot::compile_file_to_jvm(s, o, l)),
        ("riscv32", |s, o, l| {
            lang_aot::compile_file_to_riscv32_bin(s, o, l)
        }),
        ("intel8008", |s, o, l| {
            lang_aot::compile_file_to_intel8008_bin(s, o, l)
        }),
        ("armv7", |s, o, l| {
            lang_aot::compile_file_to_armv7_bin(s, o, l)
        }),
        ("arm1", |s, o, l| {
            lang_aot::compile_file_to_arm1_bin(s, o, l)
        }),
        ("mos6502", |s, o, l| {
            lang_aot::compile_file_to_mos6502_bin(s, o, l)
        }),
        ("m68k", |s, o, l| {
            lang_aot::compile_file_to_m68k_bin(s, o, l)
        }),
        ("mips-r2000", |s, o, l| {
            lang_aot::compile_file_to_mips_r2000_bin(s, o, l)
        }),
        ("z80", |s, o, l| lang_aot::compile_file_to_z80_bin(s, o, l)),
        ("intel8051", |s, o, l| {
            lang_aot::compile_file_to_intel8051_bin(s, o, l)
        }),
        ("intel8086", |s, o, l| {
            lang_aot::compile_file_to_intel8086_bin(s, o, l)
        }),
        ("sparc-v8", |s, o, l| {
            lang_aot::compile_file_to_sparc_v8_bin(s, o, l)
        }),
        ("ge225", |s, o, l| {
            lang_aot::compile_file_to_ge225_bin(s, o, l)
        }),
        ("ibm704", |s, o, l| {
            lang_aot::compile_file_to_ibm704_bin(s, o, l)
        }),
        ("intel8080", |s, o, l| {
            lang_aot::compile_file_to_intel8080_bin(s, o, l)
        }),
    ];
    let (dir, src) = write_source("fn main() { port_write(0, 1); }");
    let out = dir.path().join("out");
    for (name, emit) in targets {
        let error = emit(&src, &out, Language::Nib).expect_err(name);
        assert!(
            matches!(error, LangAotError::PortsUnsupported(_)),
            "{name}: {error}"
        );
        let text = error.to_string();
        assert!(
            text.starts_with(&format!("target.{name}.no-ports: ")),
            "{text}"
        );
        assert!(!out.exists(), "{name} wrote output");
    }
}

/// The module-level entry points refuse too, and so does Ingot-4, which has no
/// code generator here yet (#21446).
#[test]
fn module_entry_points_and_ingot4_refuse() {
    let source = "fn main() -> u4 { return port_read(0); }";
    let module = lang_aot::compile_source_to_iir(Language::Nib, source, "m").expect("IIR");
    for (name, error) in [
        (
            "llvm",
            lang_aot::compile_source_to_llvm(Language::Nib, source, "m").err(),
        ),
        ("wasm", lang_aot::compile_iir_to_wasm(module.clone()).err()),
        (
            "jvm",
            lang_aot::compile_iir_to_jvm_class(module.clone(), "M").err(),
        ),
        (
            "clr",
            lang_aot::compile_iir_to_cil_artifact(module.clone(), "m").err(),
        ),
        (
            "clr",
            lang_aot::compile_iir_to_cil_text(module.clone(), "m").err(),
        ),
        (
            "clr",
            lang_aot::compile_source_to_typed_cil_artifact(Language::Nib, source, "m").err(),
        ),
        (
            "beam",
            lang_aot::compile_iir_to_beam(module.clone(), "m").err(),
        ),
        (
            "native",
            lang_aot::compile_iir_to_host_executable(&module, std::path::Path::new("x")).err(),
        ),
    ] {
        let text = error.expect(name).to_string();
        assert!(
            text.starts_with(&format!("target.{name}.no-ports: ")),
            "{name}: {text}"
        );
    }
    let ingot4 = lang_aot::check_ports_for("ingot4", &module).unwrap_err();
    assert_eq!(
        ingot4.to_string(),
        "target.ingot4.no-ports: function `main` uses port I/O (`io_in`): Ingot-4 (PF46) has \
         21 opcodes and no I/O instruction (no WRR, RDR or WMP)"
    );
}

/// Programs without ports compile to the bytes `origin/main` produced before
/// the port built-ins existed.  The expected images were captured by running
/// the merge base (63443e21b1c) over these sources.
#[test]
fn images_of_programs_without_ports_are_unchanged() {
    const GOLDEN: &[(&str, &str)] = &[
    (
    "fn main() -> u4 { return 5; }",
        "D5 40 00",
    ),
    (
    "fn main() -> u4 { let a: u4 = 9; let b: u4 = 8; return a +% b; }",
        "D9 B0 A0 B1 D8 B2 A2 B3 A1 F1 83 40 00",
    ),
    (
    "fn main() { let a: u4 = 1; let b: u4 = a; let c: u4 = b +% a +% b; }",
        "D1 B0 A0 B1 A1 B2 A2 F1 81 B3 A3 F1 82 B4 A4 B5 40 00",
    ),
    (
    "static s: u4 = 3; fn main() -> u4 { let x: u4 = s; s = x +% 2; return s; }",
        "D3 B2 D0 FD 20 00 21 A2 E0 D0 FD 20 00 21 E9 B3 A3 B4 D2 B5 A4 F1 85 B6 D0 FD 20 00 21 A6 E0 D0 FD 20 00 21 E9 40 00",
    ),
    (
    "static s: u4 = 0; static t: u4 = 0; fn main() { s = 7; t = s; s = t +% s; }",
        "D0 B2 D0 FD 20 00 21 A2 E0 D0 B3 D0 FD 20 01 21 A3 E0 D7 B4 D0 FD 20 00 21 A4 E0 D0 FD 20 00 21 E9 B5 D0 FD 20 01 21 A5 E0 D0 FD 20 01 21 E9 B6 D0 FD 20 00 21 E9 B7 A6 F1 87 B8 D0 FD 20 00 21 A8 E0 40 00",
    ),
    (
    "fn main() -> u4 { let x: u4 = 1; x = x +% 1; x = x +% x; x = 3; return x; }",
        "D1 B0 A0 B1 D1 B2 A1 F1 82 B3 A3 B4 A4 F1 84 B5 A5 B6 D3 B7 A7 B8 A8 40 00",
    ),
    (
    "fn helper() -> u4 { return 1; } fn main() -> u4 { return 2; }",
        "D1 40 00 D2 40 00",
    ),
    (
    "fn main() -> u4 { let a: u4 = 1; let b: u4 = 2; let c: u4 = 3; let d: u4 = 4; \
     let e: u4 = 5; let f: u4 = 6; return a +% b +% c +% d +% e +% f; }",
        "D1 B0 A0 B1 D2 B2 A2 B3 D3 B4 A4 B5 D4 B6 A6 B7 D5 B8 A8 B9 D6 BA AA BB A1 F1 83 BC AC F1 85 BD AD F1 87 BE AE F1 89 BF AF F1 8B 40 00",
    ),
    ];
    let dir = std::env::temp_dir();
    for (i, (program, want)) in GOLDEN.iter().enumerate() {
        let src = dir.join(format!("nib_golden_{}_{i}.nib", std::process::id()));
        let out = src.with_extension("bin");
        std::fs::write(&src, program).expect("write source");
        compile_file_to_intel4004_bin(&src, &out, Language::Nib).expect(program);
        let image = std::fs::read(&out).expect("read image");
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(&out);
        let got: Vec<String> = image.iter().map(|b| format!("{b:02X}")).collect();
        assert_eq!(got.join(" "), *want, "{program}");
    }
}

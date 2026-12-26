//! Standard input and output are **bytes** on real CoreCLR (#23323).
//!
//! The CLR's `Console.In` and `Console.Out` are *text* streams: they decode and
//! encode with the console's encoding, UTF-8 on Linux. Read through them, the
//! three input bytes `C3 A9 FF` are not three values:
//!
//! ```text
//!   stdin bytes      C3 A9        FF
//!   Console.Read()   U+00E9 (é)   U+FFFD (the "replacement character")
//!   VM, JVM, native  195, 169     255
//! ```
//!
//! So a Brainfuck echo program printed different bytes on CLR than everywhere
//! else, silently. These tests run the emitted IL on real `dotnet`, feed it
//! every byte value, and compare the **exact** bytes it writes with what the VM
//! writes for the same module and the same input.
//!
//! Each test skips when `dotnet` or `ilasm` is absent, like the other
//! `clr_real_*` files.

mod clr_support;

use std::collections::VecDeque;
use std::io::Write as _;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use clr_simulator::{CLRSimulator, MethodCode};
use iir_to_cil_bytecode::{lower_typed_scalars_to_cil, IIRClrConfig};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use lang_aot::{compile_iir_to_cil_text, compile_source_to_iir, Language};
use vm_core::core::VMCore;
use vm_core::value::Value;

/// Every byte value once, in order.
fn all_bytes() -> Vec<u8> {
    (0..=255).collect()
}

/// Run `module` on the VM with `input` on stdin; return the bytes it writes.
///
/// The VM has no host I/O of its own, so the builtins are registered here over
/// in-memory byte queues: this is the reference behaviour, with no encoding
/// anywhere in it.
fn on_vm(mut module: IIRModule, input: &[u8]) -> Vec<u8> {
    let entry = module.entry_point.clone().unwrap_or_else(|| "main".into());
    let stdin = Arc::new(Mutex::new(input.iter().copied().collect::<VecDeque<u8>>()));
    let stdout = Arc::new(Mutex::new(Vec::<u8>::new()));
    let mut vm = VMCore::new();

    let queue = Arc::clone(&stdin);
    vm.builtins_mut().register("getchar", move |_| {
        // Brainfuck's convention on this column: EOF reads as 0.
        Ok(Value::Int(queue.lock().unwrap().pop_front().map_or(0, i64::from)))
    });
    let queue = Arc::clone(&stdin);
    vm.builtins_mut().register("input_more", move |_| {
        Ok(Value::Int(i64::from(!queue.lock().unwrap().is_empty())))
    });
    let queue = Arc::clone(&stdin);
    vm.builtins_mut().register("input_str", move |_| Ok(Value::str(take_line(&queue))));
    let queue = Arc::clone(&stdin);
    vm.builtins_mut().register("input_i64", move |_| {
        let line = take_line(&queue);
        Ok(Value::Int(String::from_utf8_lossy(&line).trim().parse().unwrap_or(0)))
    });
    let out = Arc::clone(&stdout);
    vm.builtins_mut().register("putchar", move |args| {
        let byte = args.first().and_then(Value::as_i64).unwrap_or(0) & 0xFF;
        out.lock().unwrap().push(byte as u8);
        Ok(Value::Null)
    });
    let out = Arc::clone(&stdout);
    vm.builtins_mut().register("print_str", move |args| {
        let bytes = args.first().and_then(Value::as_bytes).unwrap_or(b"");
        out.lock().unwrap().extend_from_slice(bytes);
        Ok(Value::Null)
    });
    for (name, newline) in [("print_i64", "\n"), ("write_i64", "")] {
        let out = Arc::clone(&stdout);
        vm.builtins_mut().register(name, move |args| {
            let n = args.first().and_then(Value::as_i64).unwrap_or(0);
            write!(out.lock().unwrap(), "{n}{newline}").expect("write to a Vec");
            Ok(Value::Null)
        });
    }

    vm.execute(&mut module, &entry, &[]).expect("VM run");
    let bytes = stdout.lock().unwrap().clone();
    bytes
}

/// The bytes up to the next LF (consumed, not kept) or the end of input.
fn take_line(queue: &Mutex<VecDeque<u8>>) -> Vec<u8> {
    let mut queue = queue.lock().unwrap();
    std::iter::from_fn(|| queue.pop_front()).take_while(|&b| b != b'\n').collect()
}

/// Assemble `il` with real `ilasm`, run it on real `dotnet` with `input` on
/// stdin and `env` added to the child process, and return what it wrote.
/// `None` means the toolchain is absent.
fn run_il(il: &str, input: &[u8], env: &[(&str, &str)]) -> Option<Output> {
    let dotnet = Command::new("dotnet").arg("--version").output();
    let ilasm = clr_support::find_ilasm();
    let (true, Some(ilasm)) = (dotnet.is_ok_and(|o| o.status.success()), ilasm) else {
        eprintln!("skipped: dotnet or ilasm is absent");
        return None;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let il_path = dir.path().join("Main.il");
    let dll = dir.path().join("Main.dll");
    std::fs::write(&il_path, il).expect("write .il");
    let asm = Command::new(&ilasm)
        .args(["-dll=false", "-exe"])
        .arg(format!("-output={}", dll.display()))
        .arg(&il_path)
        .output()
        .expect("spawn ilasm");
    assert!(
        asm.status.success() && dll.exists(),
        "ilasm failed: {}\n{il}",
        String::from_utf8_lossy(&asm.stdout)
    );
    std::fs::write(
        dir.path().join("Main.runtimeconfig.json"),
        r#"{ "runtimeOptions": { "tfm": "net9.0", "framework": { "name": "Microsoft.NETCore.App", "version": "9.0.0" } } }"#,
    )
    .expect("write runtimeconfig");

    let mut child = Command::new("dotnet")
        .arg(&dll)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dotnet");
    // The inputs here are far below a pipe's buffer, so writing all of it before
    // reading the output cannot deadlock. Dropping the handle closes stdin.
    child.stdin.take().expect("piped stdin").write_all(input).expect("feed stdin");
    let out = child.wait_with_output().expect("collect dotnet output");
    assert!(out.status.success(), "dotnet failed: {}", String::from_utf8_lossy(&out.stderr));
    Some(out)
}

/// The stdout bytes of `module` on real CoreCLR.
fn on_clr(module: IIRModule, input: &[u8], env: &[(&str, &str)]) -> Option<Vec<u8>> {
    let il = compile_iir_to_cil_text(module, "Main").expect("emit .il");
    run_il(&il, input, env).map(|out| out.stdout)
}

/// The CLR and the VM write the same bytes, and they are `expected`.
fn assert_same_bytes(module: IIRModule, input: &[u8], expected: &[u8]) {
    let vm = on_vm(module.clone(), input);
    assert_eq!(vm, expected, "VM, the reference");
    if let Some(clr) = on_clr(module, input, &[]) {
        assert_eq!(clr, vm, "CLR differs from the VM");
    }
}

fn brainfuck(source: &str) -> IIRModule {
    compile_source_to_iir(Language::Brainfuck, source, "Main").expect("compile Brainfuck")
}

/// `,.` 256 times: each byte value, NUL included, is read and written back.
#[test]
fn brainfuck_echoes_all_256_byte_values() {
    let input = all_bytes();
    assert_same_bytes(brainfuck(&",.".repeat(256)), &input, &input);
}

/// The canonical `cat` runs until EOF. NUL ends it, so the input has none.
#[test]
fn brainfuck_cat_stops_at_eof_and_keeps_utf8_bytes_apart() {
    let mut input = vec![0xC3, 0xA9, 0xFF];
    input.extend(1..=255u8);
    assert_same_bytes(brainfuck(",[.,]"), &input, &input);
}

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn builtin(dest: Option<&str>, name: &str, args: &[&str], ty: &str) -> IIRInstr {
    let mut srcs = vec![var(name)];
    srcs.extend(args.iter().map(|a| var(a)));
    IIRInstr::new("call_builtin", dest.map(Into::into), srcs, ty)
}

fn main_module(body: Vec<IIRInstr>) -> IIRModule {
    let mut module = IIRModule::new("Main", "test");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
    module
}

/// `input_more` and `input_str`: peek, then read a line, until EOF. The peek
/// must hand the byte it looked at to the read that follows. All 256 values go
/// in; LF (10) splits them into two lines, and each is written back with one,
/// so the output is the input plus a final LF. CR is ordinary content.
#[test]
fn lines_of_raw_bytes_survive_peeking() {
    let module = main_module(vec![
        IIRInstr::new("const", Some("lf".into()), vec![Operand::Int(10)], "i64"),
        IIRInstr::new("label", None, vec![var("next")], "void"),
        builtin(Some("more"), "input_more", &[], "i64"),
        IIRInstr::new("jmp_if_false", None, vec![var("more"), var("done")], "void"),
        builtin(Some("line"), "input_str", &[], "str"),
        IIRInstr::new("print_str", None, vec![var("line")], "void"),
        builtin(None, "putchar", &["lf"], "void"),
        IIRInstr::new("jmp", None, vec![var("next")], "void"),
        IIRInstr::new("label", None, vec![var("done")], "void"),
        IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![var("z")], "i64"),
    ]);
    let input = all_bytes();
    let mut expected = input.clone();
    expected.push(b'\n');
    assert_same_bytes(module, &input, &expected);
}

/// A program that prints the name of the culture .NET chose for the process.
const CULTURE_PROBE_IL: &str = r#".assembly extern System.Runtime { .publickeytoken = (B0 3F 5F 7F 11 D5 0A 3A) .ver 9:0:0:0 }
.assembly extern System.Console { .publickeytoken = (B0 3F 5F 7F 11 D5 0A 3A) .ver 9:0:0:0 }
.assembly Main {}
.class public auto ansi beforefieldinit MainProgram extends [System.Runtime]System.Object {
  .method public static void Run() cil managed {
    .entrypoint
    .maxstack 1
    call class [System.Runtime]System.Globalization.CultureInfo [System.Runtime]System.Globalization.CultureInfo::get_CurrentCulture()
    callvirt instance string [System.Runtime]System.Globalization.CultureInfo::get_Name()
    call void [System.Console]System.Console::Write(string)
    ret
  }
}
"#;

/// `input_i64`, `print_i64`, `write_i64` and the launcher's entry result read
/// and write ASCII digits, signs and LF, whatever the host's locale. A Swedish
/// locale spells the minus sign U+2212, and `ar_SA` and `he_IL` put an
/// invisible direction mark before it, so a culture-dependent parse reads
/// `-42` and `+5` as zero.
///
/// The probe first shows that .NET really took the culture from `LC_ALL`.
/// Without ICU it would not (invariant globalization), and the comparisons
/// after it would pass while testing nothing.
#[test]
fn integers_are_the_same_bytes_in_any_locale() {
    let module = main_module(vec![
        builtin(Some("n"), "input_i64", &[], "i64"),
        builtin(None, "print_i64", &["n"], "void"),
        builtin(None, "write_i64", &["n"], "void"),
        builtin(Some("m"), "input_i64", &[], "i64"),
        builtin(None, "print_i64", &["m"], "void"),
        IIRInstr::new("ret", None, vec![var("n")], "i64"),
    ]);
    // .NET on Windows takes its culture from the user's regional settings, not
    // from `LC_ALL`/`LANG`, so these environment variables cannot select a
    // culture there. Rather than fail the culture probe below, say so and skip.
    if cfg!(windows) {
        eprintln!("skipped: LC_ALL does not select the .NET culture on Windows");
        return;
    }
    let (input, expected) = (b"-42\n+5\n", b"-42\n-425\n");
    assert_eq!(on_vm(module.clone(), input), expected, "VM, the reference");
    let il = compile_iir_to_cil_text(module, "Main").expect("emit .il");

    for (locale, culture) in [("sv_SE", "sv-SE"), ("ar_SA", "ar-SA"), ("he_IL", "he-IL")] {
        let posix = format!("{locale}.UTF-8");
        let env = [
            ("LC_ALL", posix.as_str()),
            ("LANG", posix.as_str()),
            ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "0"),
        ];
        let Some(probe) = run_il(CULTURE_PROBE_IL, b"", &env) else {
            return;
        };
        assert_eq!(String::from_utf8_lossy(&probe.stdout), culture, "culture in effect");

        let out = run_il(&il, input, &env).expect("the probe ran, so the toolchain is present");
        assert_eq!(out.stdout, expected, "CLR stdout under {locale}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("<<EXIT>>-42<</EXIT>>"), "CLR result under {locale}: {err:?}");
    }
}

/// The line `input_str` returns on the in-repo `clr-simulator`, running the
/// encoded CIL of a `main` that reads one line and returns it.
fn on_simulator(input: &[u8]) -> Vec<u8> {
    let mut module = IIRModule::new("Main", "test");
    module.entry_point = Some("main".into());
    module.add_or_replace(IIRFunction::new(
        "main",
        vec![],
        "str",
        vec![
            builtin(Some("line"), "input_str", &[], "str"),
            IIRInstr::new("ret", None, vec![var("line")], "str"),
        ],
    ));
    let artifact = lower_typed_scalars_to_cil(&module, &IIRClrConfig::default()).expect("lower");
    let methods = artifact
        .methods
        .iter()
        .map(|m| MethodCode {
            body: m.body.clone(),
            num_locals: m.local_types.len(),
            num_args: m.parameter_types.len(),
        })
        .collect();
    let mut sim = CLRSimulator::new();
    sim.load_program(methods, 0);
    sim.set_input(input);
    sim.run(100);
    assert!(sim.halted);
    let line = sim.stack[0].expect("a string result");
    sim.string_bytes(line).expect("string bytes").to_vec()
}

/// The simulator and real CoreCLR end a line in the same place: at LF only, so
/// a CR before it is content. Both read the line with `input_str`; the real
/// program prints it, the simulated one returns it, because the simulator's
/// lowering has no output of strings.
#[test]
fn the_simulator_and_coreclr_read_the_same_line() {
    let module = main_module(vec![
        builtin(Some("line"), "input_str", &[], "str"),
        IIRInstr::new("print_str", None, vec![var("line")], "void"),
        IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
        IIRInstr::new("ret", None, vec![var("z")], "i64"),
    ]);
    for (input, expected) in [
        (&b"last\r\n"[..], &b"last\r"[..]),
        (b"last\r", b"last\r"),
        (b"last\r\r\nnext", b"last\r\r"),
        (b"\r\n", b"\r"),
        (b"a\rb\n", b"a\rb"),
        (b"\xC3\xA9\xFF\n", b"\xC3\xA9\xFF"),
        (b"", b""),
    ] {
        assert_eq!(on_simulator(input), expected, "simulator, {input:?}");
        assert_same_bytes(module.clone(), input, expected);
    }
}

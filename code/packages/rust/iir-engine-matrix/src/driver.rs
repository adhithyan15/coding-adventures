//! Engine drivers: one [`Driver`] implementation per engine under test.
//!
//! The oracle lives in [`crate::oracle`]. A driver compiles (or interprets)
//! a case's [`IIRModule`] and classifies what it observed as an
//! [`Outcome`]. Drivers never adjust the oracle; disagreement fails the
//! matrix.
//!
//! [`IIRModule`]: interpreter_ir::module::IIRModule
//! [`Outcome`]: crate::Outcome

use interpreter_ir::module::IIRModule;

use crate::Outcome;

/// An engine under test.
pub trait Driver {
    /// Stable engine name, used in failure messages.
    fn name(&self) -> &'static str;
    /// Execute the case and classify what happened.
    fn run(&self, module: &IIRModule) -> Outcome;
}

/// Every driver the matrix checks, in order.
pub fn all() -> Vec<Box<dyn Driver>> {
    vec![Box::new(Aarch64), Box::new(Jit), Box::new(Riscv)]
}

/// `aarch64`: `twig-aot` compiles the module to a Mach-O executable which
/// runs as a subprocess. The value travels on stdout: the driver appends
/// an `io_out` print of the returned variable to its own copy of the
/// module (other drivers never see it — `io_out` means port I/O in
/// `vm-core`, printing here), and parses the first stdout line. The exit
/// code still carries the value mod 256, and the driver checks the two
/// channels agree, so a print-lowering bug reads as a crash, not a value.
///
/// Unix-only: other hosts report every case as refused (never silently
/// green — a refused column is explicit, like the conformance ledger's
/// `not-run`).
pub struct Aarch64;

impl Driver for Aarch64 {
    fn name(&self) -> &'static str {
        "aarch64"
    }

    #[cfg(unix)]
    fn run(&self, module: &IIRModule) -> Outcome {
        use interpreter_ir::instr::{IIRInstr, Operand};
        use std::io::Read as _;

        let mut module = module.clone();
        let printed = match module.get_function_mut("main") {
            Some(func) => {
                let ret_at = func.instructions.iter().position(|i| i.op == "ret");
                match ret_at {
                    Some(at) => match func.instructions[at].srcs.first() {
                        Some(Operand::Var(name)) => {
                            let name = name.clone();
                            func.instructions.insert(
                                at,
                                IIRInstr::new("io_out", None, vec![Operand::Var(name)], "void"),
                            );
                            true
                        }
                        _ => false,
                    },
                    None => false,
                }
            }
            None => false,
        };
        if !printed {
            return Outcome::Crashed("aarch64 driver: no result var to print".to_string());
        }
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => return Outcome::Crashed(format!("tempdir: {e}")),
        };
        let exe = dir.path().join("matrix-case");
        if let Err(e) = twig_aot::compile_module_to_macos_executable(&module, &exe) {
            return Outcome::Crashed(format!("aot refused: {e:?}"));
        }
        let mut child = match std::process::Command::new(&exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(e) => return Outcome::Crashed(format!("spawn: {e}")),
        };
        // The cases are straight-line arithmetic: a minute is an eternity;
        // anything slower is a hang, not a result.
        let timeout = std::time::Duration::from_secs(60);
        let start = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut stdout = String::new();
                    if let Some(mut out) = child.stdout.take() {
                        let _ = out.read_to_string(&mut stdout);
                    }
                    let mut stderr = String::new();
                    if let Some(mut err) = child.stderr.take() {
                        let _ = err.read_to_string(&mut stderr);
                    }
                    let _ = child.wait();
                    return match status.code() {
                        Some(code) => match stdout.lines().next() {
                            Some(line) => match line.trim().parse::<i64>() {
                                Ok(value) if value.rem_euclid(256) == i64::from(code) => {
                                    Outcome::Value(value)
                                }
                                Ok(value) => Outcome::Crashed(format!(
                                    "print/ret disagree: stdout {value}, exit {code}"
                                )),
                                Err(_) => Outcome::Crashed(format!("unparsable stdout: {line:?}")),
                            },
                            None => Outcome::Crashed("no stdout line".to_string()),
                        },
                        // `__twig_trap` names the kind on stderr (`trap:
                        // Trap.Kind`) before aborting: a signal with that
                        // line is an observed trap, not a crash. A signal
                        // without it (segfault, bus error) stays a crash.
                        None => match trap_kind(&stderr) {
                            Some(kind) => Outcome::Trap(kind),
                            None => Outcome::Crashed("killed by a signal".to_string()),
                        },
                    };
                }
                Ok(None) => {
                    if start.elapsed() > timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Outcome::Crashed("timeout".to_string());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(e) => {
                    let _ = child.kill();
                    return Outcome::Crashed(format!("wait: {e}"));
                }
            }
        }
    }

    #[cfg(not(unix))]
    fn run(&self, _module: &IIRModule) -> Outcome {
        Outcome::Crashed("aarch64 driver needs a Unix host".to_string())
    }
}

/// `riscv`: the same module through `riscv-backend` into the in-tree
/// RV32I simulator. Like the JIT column, compilation is eager and the
/// observation is the simulated value — `i32`, so every matrix value
/// fits with room. Whatever the backend does on overflow (trap service,
/// wrap, halt) is what the matrix pins.
pub struct Riscv;

impl Driver for Riscv {
    fn name(&self) -> &'static str {
        "riscv"
    }

    fn run(&self, module: &IIRModule) -> Outcome {
        let Some(func) = module.get_function("main") else {
            return Outcome::Crashed("riscv driver: no main".to_string());
        };
        let inferred = aot_core::infer::infer_types(func);
        let cir = aot_core::specialise::aot_specialise(func, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: func.name.as_str(),
            params: func.params.as_slice(),
            return_type: func.return_type.as_str(),
        };
        let bytes = match riscv_backend::compile(&ctx, &cir) {
            Ok(bytes) => bytes,
            Err(e) => return Outcome::Crashed(format!("riscv refused: {e:?}")),
        };
        match riscv_backend::run_binary(&bytes, &[]) {
            Ok(run) => Outcome::Value(i64::from(run.return_value)),
            Err(e) => Outcome::Crashed(format!("riscv error: {e:?}")),
        }
    }
}

/// The trap kind from a `trap: Trap.Kind` stderr line, if present.
#[cfg(unix)]
fn trap_kind(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        if let Some(kind) = line.strip_prefix("trap: ") {
            let kind = kind.trim();
            if !kind.is_empty() {
                return Some(kind.to_string());
            }
        }
    }
    None
}

/// `jit`: the same module through `jit-core`'s tiered engine
/// (`GenericCirJit`), compiled eagerly. The honesty rule mirrors
/// `nib_conformance`'s JIT column: only a function the backend compiled
/// counts — a decline is reported explicitly and never silently
/// re-executed by the interpreter, which would just echo the oracle.
pub struct Jit;

impl Driver for Jit {
    fn name(&self) -> &'static str {
        "jit"
    }

    fn run(&self, module: &IIRModule) -> Outcome {
        let mut module = module.clone();
        iir_builtin_lowering::lower_global_io(&mut module);
        if iir_builtin_lowering::lower_closures_to_heap(&mut module).is_err() {
            return Outcome::Crashed("jit driver: closure lowering refused".to_string());
        }
        if iir_builtin_lowering::lower_heap_builtins(&mut module).is_err() {
            return Outcome::Crashed("jit driver: heap lowering refused".to_string());
        }
        iir_builtin_lowering::intern_symbols_structural(&mut module);
        let mut vm = vm_core::VMCore::new();
        let backend = jit_core::GenericCirJit::new();
        let mut jit = jit_core::core::JITCore::new(&mut vm, Box::new(backend));
        let _ = jit.compile(&mut vm, &module, "main");
        if !jit.is_compiled("main") {
            return Outcome::Crashed("jit declined to compile".to_string());
        }
        match jit.execute(&mut vm, &mut module, "main", &[]) {
            Ok(value) => match value.and_then(|v| v.as_i64()) {
                Some(n) => Outcome::Value(n),
                None => Outcome::Crashed("jit returned no integer".to_string()),
            },
            Err(vm_core::VMError::Trap { kind, .. }) => Outcome::Trap(kind),
            Err(e) => Outcome::Crashed(format!("jit error: {e:?}")),
        }
    }
}

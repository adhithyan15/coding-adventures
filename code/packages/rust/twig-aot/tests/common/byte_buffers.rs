//! The same byte-buffer contract is exercised by all three native smoke suites.

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use std::process::Command;

#[cfg(target_os = "linux")]
use twig_aot::compile_module_to_linux_executable as compile_native;
#[cfg(target_os = "macos")]
use twig_aot::compile_module_to_macos_executable as compile_native;
#[cfg(target_os = "windows")]
use twig_aot::compile_module_to_windows_executable as compile_native;

#[test]
fn native_byte_buffer_boundaries() {
    let dir = tempfile::tempdir().expect("tempdir");
    for (len, index, trap, allocate) in [
        (2, 1, None, "alloc_bytes"),
        (0, 0, Some("Trap.Bounds"), "alloc_bytes"),
        (2, 2, Some("Trap.Bounds"), "alloc_bytes"),
        (2, -1, Some("Trap.Bounds"), "alloc_bytes"),
        (2, 0, Some("Trap.Type"), "alloc_array"),
    ] {
        for write in [false, true] {
            let constant = |name: &str, value| {
                IIRInstr::new("const", Some(name.into()), vec![Operand::Int(value)], "i64")
            };
            let var = |name: &str| Operand::Var(name.into());
            let allocation = if write && allocate == "alloc_bytes" {
                IIRInstr::new(
                    "call_builtin",
                    Some("buf".into()),
                    vec![var("alloc_bytes"), var("len")],
                    "i64",
                )
            } else {
                let ty = if allocate == "alloc_array" { "array<i64>" } else { "i64" };
                IIRInstr::new(allocate, Some("buf".into()), vec![var("len")], ty)
            };
            let mut instructions = vec![constant("len", len), constant("index", index), allocation];
            if write {
                instructions.extend([
                    constant("value", 511),
                    IIRInstr::new(
                        "store_byte",
                        None,
                        vec![var("buf"), var("index"), var("value")],
                        "void",
                    ),
                ]);
            }
            instructions.extend([
                IIRInstr::new(
                    "load_byte",
                    Some("byte".into()),
                    vec![var("buf"), var("index")],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![var("byte")], "i64"),
            ]);
            let mut module = IIRModule::new("byte_bounds", "lang");
            module.functions.push(IIRFunction::new("main", vec![], "i64", instructions));
            module.entry_point = Some("main".into());
            let exe = dir.path().join("byte_bounds").with_extension(std::env::consts::EXE_EXTENSION);
            compile_native(&module, &exe).expect("link native byte buffer module");
            let output = Command::new(&exe).output().expect("run native byte buffer module");
            if let Some(kind) = trap {
                assert!(!output.status.success(), "{len}, {index}, {write}");
                assert!(String::from_utf8_lossy(&output.stderr).contains(kind), "{output:?}");
            } else {
                assert_eq!(output.status.code(), Some(if write { 255 } else { 0 }), "{output:?}");
            }
        }
    }
}

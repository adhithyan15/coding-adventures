//! Run array allocation through the host's code generator and runtime.
#![cfg(any(
    all(target_arch = "x86_64", any(target_os = "linux", target_os = "windows")),
    all(target_arch = "aarch64", target_os = "macos"),
))]

use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use std::process::Command;

#[cfg(target_os = "linux")]
use twig_aot::compile_module_to_linux_executable as compile_native;
#[cfg(target_os = "macos")]
use twig_aot::compile_module_to_macos_executable as compile_native;
#[cfg(target_os = "windows")]
use twig_aot::compile_module_to_windows_executable as compile_native;

#[test]
fn native_array_allocation_endings() {
    let tmp = tempfile::tempdir().expect("tempdir");
    for (index, ty) in ["array<i64>", "array<str>"].into_iter().enumerate() {
        for (count, ending) in [
            (0, None),
            (3, None),
            (-1, Some("trap: Trap.Bounds")),
            (i64::MAX, Some("HeapLimitExceeded")),
        ] {
            let var = |name: &str| Operand::Var(name.into());
            let instructions = vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(count)], "i64"),
                IIRInstr::new("alloc_array", Some("arr".into()), vec![var("n")], ty),
                IIRInstr::new("array_len", Some("size".into()), vec![var("arr")], "i64"),
                IIRInstr::new("ret", None, vec![var("size")], "i64"),
            ];
            let mut module = IIRModule::new("array_size", "lang");
            module.functions.push(IIRFunction::new("main", vec![], "i64", instructions));
            module.entry_point = Some("main".into());
            let exe = tmp.path().join(format!("arr_{index}_{count}"))
                .with_extension(std::env::consts::EXE_EXTENSION);
            compile_native(&module, &exe).expect("compile and link array allocation");
            let output = Command::new(&exe).output().expect("run native array allocation");
            if let Some(ending) = ending {
                assert!(!output.status.success(), "{ty} count={count}");
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(stderr.lines().any(|line| line == ending), "{stderr:?}");
            } else {
                assert_eq!(output.status.code(), Some(count as i32), "{output:?}");
            }
        }
    }
}

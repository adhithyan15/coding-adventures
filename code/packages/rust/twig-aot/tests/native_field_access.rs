//! Exercise checked field reads and writes through the executable ABI.
#![cfg(any(
    all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ),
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
fn native_cells_preserve_signed_words_for_both_layouts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let var = |name: &str| Operand::Var(name.into());
    for (size, slot) in [(vec![], 1), (vec![Operand::Int(24)], 2)] {
        let instructions = vec![
            IIRInstr::new("alloc", Some("cell".into()), size, "ref<Cell>"),
            IIRInstr::new("const", Some("word".into()), vec![Operand::Int(-8)], "i64"),
            IIRInstr::new(
                "field_store",
                None,
                vec![var("cell"), Operand::Int(slot), var("word")],
                "void",
            ),
            IIRInstr::new(
                "field_load",
                Some("loaded".into()),
                vec![var("cell"), Operand::Int(slot)],
                "i64",
            ),
            IIRInstr::new("const", Some("bias".into()), vec![Operand::Int(52)], "i64"),
            IIRInstr::new(
                "add",
                Some("answer".into()),
                vec![var("bias"), var("loaded")],
                "i64",
            ),
            IIRInstr::new("ret", None, vec![var("answer")], "i64"),
        ];
        let mut module = IIRModule::new("checked_cell", "lang");
        module
            .functions
            .push(IIRFunction::new("main", vec![], "i64", instructions));
        module.entry_point = Some("main".into());
        let exe = tmp
            .path()
            .join(format!("cell_{slot}"))
            .with_extension(std::env::consts::EXE_EXTENSION);
        compile_native(&module, &exe).expect("compile and link native cell access");
        let output = Command::new(&exe).output().expect("run native cell access");
        assert_eq!(output.status.code(), Some(44), "{output:?}");
    }
}

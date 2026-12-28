//! Emit bounded native fixtures for #23858 without executing their code.
//!
//! These are observations of the mixed precise/conservative collector, not a
//! promise that an unreachable object is reclaimed in a particular cycle. Keep
//! the original regression intact. Retain whole images before launching them.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gc_frame_diagnostic: {error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = PathBuf::from(args.next().ok_or("expected one NEW output directory")?);
    if args.next().is_some() {
        return Err("expected exactly one NEW output directory".into());
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        linux::emit(&output)
    }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    {
        let _ = output;
        Err("requires a Linux x86-64 host".into())
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use interpreter_ir::function::IIRFunction;
    use interpreter_ir::instr::{IIRInstr, Operand};
    use interpreter_ir::module::IIRModule;
    use std::path::Path;

    #[derive(Clone, Copy)]
    enum ResultWord {
        LiveBytes,
        FreedObjects,
    }

    fn strings() -> Vec<IIRInstr> {
        vec![
            IIRInstr::new(
                "str_const",
                Some("a".into()),
                vec![Operand::Str("AB".into())],
                "str",
            ),
            IIRInstr::new(
                "str_const",
                Some("b".into()),
                vec![Operand::Str("CDE".into())],
                "str",
            ),
            IIRInstr::new(
                "call_builtin",
                Some("c".into()),
                vec![
                    Operand::Var("str_concat".into()),
                    Operand::Var("a".into()),
                    Operand::Var("b".into()),
                ],
                "str",
            ),
        ]
    }

    fn fixture(helper: bool, collect: bool, scrub_words: usize, result: ResultWord) -> IIRModule {
        let mut module = IIRModule::new("gc_frame_diagnostic", "twig");
        let mut body = if helper {
            let mut mk = strings();
            mk.push(IIRInstr::new(
                "ret",
                None,
                vec![Operand::Var("c".into())],
                "str",
            ));
            module.add_or_replace(IIRFunction::new("mk", vec![], "str", mk));
            vec![IIRInstr::new(
                "call",
                Some("c".into()),
                vec![Operand::Var("mk".into())],
                "str",
            )]
        } else {
            strings()
        };
        if scrub_words != 0 {
            // Every definition is an integer zero. The real emitted stores and
            // frame extent are inspected separately; this is not a GC override.
            let mut scrub: Vec<_> = (0..scrub_words)
                .map(|i| {
                    IIRInstr::new("const", Some(format!("z{i}")), vec![Operand::Int(0)], "i64")
                })
                .collect();
            scrub.push(IIRInstr::new(
                "ret",
                None,
                vec![Operand::Var(format!("z{}", scrub_words - 1))],
                "i64",
            ));
            module.add_or_replace(IIRFunction::new("scrub", vec![], "i64", scrub));
            body.push(IIRInstr::new(
                "call",
                Some("scrubbed".into()),
                vec![Operand::Var("scrub".into())],
                "i64",
            ));
        }
        if collect {
            body.push(IIRInstr::new(
                "call_builtin",
                Some("freed".into()),
                vec![Operand::Var("gc_collect_precise".into())],
                "i64",
            ));
        }
        // Keep the live-byte call even in freed-count fixtures, so they differ
        // only in the selected return word rather than omitting a call site.
        body.push(IIRInstr::new(
            "call_builtin",
            Some("live".into()),
            vec![Operand::Var("gc_live_bytes".into())],
            "i64",
        ));
        let selected = match result {
            ResultWord::LiveBytes => "live",
            ResultWord::FreedObjects => "freed",
        };
        body.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var(selected.into())],
            "i64",
        ));
        module.add_or_replace(IIRFunction::new("main", vec![], "i64", body));
        module
    }

    pub(super) fn emit(output: &Path) -> Result<(), Box<dyn std::error::Error>> {
        // create_dir refuses an existing file, directory, or symlink. Output
        // names are fixed, and no emitted program is launched by this example.
        std::fs::create_dir(output)?;
        let cases = [
            ("helper-tracked-live", true, false, 0, ResultWord::LiveBytes),
            ("helper-precise-live", true, true, 0, ResultWord::LiveBytes),
            (
                "helper-precise-freed",
                true,
                true,
                0,
                ResultWord::FreedObjects,
            ),
            ("main-precise-live", false, true, 0, ResultWord::LiveBytes),
            (
                "main-precise-freed",
                false,
                true,
                0,
                ResultWord::FreedObjects,
            ),
            ("helper-scrub32-live", true, true, 32, ResultWord::LiveBytes),
            (
                "helper-scrub128-live",
                true,
                true,
                128,
                ResultWord::LiveBytes,
            ),
            (
                "helper-scrub512-live",
                true,
                true,
                512,
                ResultWord::LiveBytes,
            ),
            (
                "helper-scrub512-freed",
                true,
                true,
                512,
                ResultWord::FreedObjects,
            ),
        ];
        for (name, helper, collect, words, result) in cases {
            write(output, name, &fixture(helper, collect, words, result))?;
        }
        let mut control = IIRModule::new("observer_control", "twig");
        control.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "const",
                    Some("answer".into()),
                    vec![Operand::Int(42)],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("answer".into())], "i64"),
            ],
        ));
        write(output, "control42", &control)
    }

    fn write(
        output: &Path,
        name: &str,
        module: &IIRModule,
    ) -> Result<(), Box<dyn std::error::Error>> {
        std::fs::write(
            output.join(format!("{name}.o")),
            twig_aot::compile_module_linux_x86_64_object(module)?,
        )?;
        twig_aot::compile_module_to_linux_executable(module, &output.join(name))?;
        println!("emitted\t{name}");
        Ok(())
    }
}

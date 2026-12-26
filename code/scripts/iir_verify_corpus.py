#!/usr/bin/env python3
"""Run every IIR front end's corpus through ``interpreter_ir::verify`` (LANG107 2.12).

This is a *local report*, not a gate: nothing in CI runs it. It answers one
question before the verifier is made mandatory: which front ends emit modules
it would reject, and under which rule?

Two corpora are used.

1. ``matrix``: the cross-language programs in ``lang-aot/tests/lang_matrix.rs``,
   compiled the way the driver compiles them (``compile_source_to_iir_at``).
2. ``<front end>``: every string literal in that front end crate's ``src/`` and
   ``tests/`` that its ``compile_source`` accepts. A literal that is not a
   program simply fails to compile and is skipped, so no per-language list has
   to be kept up to date.

Each program is checked twice: at the ``Portable`` stage (what LANG107 requires
of a front end) and at ``Lowered(Vm)``, which forgives back-end-only forms such
as the ``any`` hint and unregistered builtins. A rule that fails in both is
malformed output rather than a portability leak.

The script writes temporary integration tests into the crates, runs them and
removes them again. Run it from anywhere::

    python3 code/scripts/iir_verify_corpus.py [front-end ...]
"""

from __future__ import annotations

import os
import re
import signal
import subprocess
import sys
from pathlib import Path

RUST = Path(__file__).resolve().parents[1] / "packages" / "rust"
TEST_NAME = "zz_iir_verify_corpus_tmp"
# One crate's build and report. Generous for a cold build of ``lang-aot``.
CARGO_TIMEOUT_SECONDS = 3600

FRONT_ENDS = [
    "algol", "axiom", "brainfuck", "cobol", "dartmouth-basic", "derive",
    "flow-matic", "javascript", "macronib", "macrooct", "macsyma", "maple",
    "maxima", "mccarthy-lisp", "nib", "oct", "perl", "python", "reduce",
    "ruby", "twig", "wolfram",
]

# Shared by every generated test: verify each module and print a tally.
REPORT = r"""
#[allow(dead_code)]
fn corpus_tally(
    front_end: &str,
    modules: &[(String, interpreter_ir::IIRModule)],
) {
    use interpreter_ir::verify::{verify_with, ColumnId, StageId, VerifyOptions};
    use std::collections::{BTreeMap, BTreeSet};
    for (stage_name, stage) in [("portable", StageId::Portable), ("lowered", StageId::Lowered(ColumnId::Vm))] {
        let options = VerifyOptions { stage, ..Default::default() };
        let mut rejected = 0;
        let mut rules: BTreeMap<String, (usize, String, String)> = BTreeMap::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for (source, module) in modules {
            let Err(report) = verify_with(module, &options) else { continue };
            rejected += 1;
            let mut seen = BTreeSet::new();
            for error in &report.errors {
                // Which ops, builtins and hints are behind the V10/V24 counts.
                use interpreter_ir::verify::VerifyError as E;
                match error {
                    E::LoweredOnlyOp { at } | E::UnknownOp { at } => {
                        let instr = module
                            .functions
                            .iter()
                            .find(|f| f.name == at.function.as_str())
                            .and_then(|f| f.instructions.get(at.index));
                        if let Some(i) = instr {
                            let builtin = i.srcs.first().and_then(|s| s.as_var()).filter(|_| i.op == "call_builtin");
                            names.insert(format!("op:{}", builtin.unwrap_or(&i.op)));
                        }
                    }
                    // Where a string literal sits in a slot that may not hold one:
                    // the ops on which the engines would disagree.
                    E::WrongOperandKind { at, operand, got, .. }
                        if matches!(got, interpreter_ir::verify::OperandKind::Str) =>
                    {
                        let builtin = module
                            .functions
                            .iter()
                            .find(|f| f.name == at.function.as_str())
                            .and_then(|f| f.instructions.get(at.index))
                            .filter(|i| i.op == "call_builtin")
                            .and_then(|i| i.srcs.first().and_then(|s| s.as_var()));
                        let op = builtin.unwrap_or(at.op.as_str());
                        names.insert(format!("str:{op}[{operand}]"));
                    }
                    E::BadTypeHint { hint, .. } => {
                        names.insert(format!("hint:{}", hint.as_str()));
                    }
                    _ => {}
                }
                let debug = format!("{error:?}");
                let variant = debug.split([' ', '{']).next().unwrap_or("");
                let key = format!("{} {variant}", error.rule());
                if seen.insert(key.clone()) {
                    let short: String = source.chars().take(70).collect();
                    let entry = rules.entry(key).or_insert((0, error.to_string(), format!("{short:?}")));
                    entry.0 += 1;
                }
            }
        }
        println!("CORPUS|{front_end}|{stage_name}|{}|{rejected}", modules.len());
        if !names.is_empty() {
            let names: Vec<_> = names.into_iter().collect();
            println!("NAMES|{front_end}|{stage_name}|{}", names.join(" "));
        }
        for (rule, (count, message, source)) in rules {
            println!("RULE|{front_end}|{stage_name}|{rule}|{count}|{message}|{source}");
        }
    }
}
"""


def string_literals(text: str) -> list[str]:
    """Return every Rust string literal in ``text``, as its source token.

    The token is pasted back into Rust unchanged, so no unescaping is needed.
    Comments, char literals and byte strings are skipped.
    """
    token = re.compile(
        r"""
          //[^\n]*                          # line comment
        | /\*.*?\*/                         # block comment
        | b?'(?:\\.[^']*|[^\\'\n])'         # char or byte literal
        | b r?\#*".*?"\#*                   # byte string
        | (?P<raw>(?<![A-Za-z0-9_])r(?P<h>\#*)".*?"(?P=h))
        | (?P<str>"(?:\\.|[^"\\])*")
        """,
        re.DOTALL | re.VERBOSE,
    )
    return [m.group("raw") or m.group("str") for m in token.finditer(text)
            if m.group("raw") or m.group("str")]


def crate_test(front_end: str) -> str:
    """A test that compiles the crate's own string literals."""
    crate_dir = "twig-ir-compiler" if front_end == "twig" else f"{front_end}-iir-compiler"
    manifest = (RUST / crate_dir / "Cargo.toml").read_text()
    package = re.search(r'^name\s*=\s*"([^"]+)"', manifest, re.MULTILINE).group(1)
    literals: dict[str, None] = {}
    for folder in ("src", "tests"):
        for path in sorted((RUST / crate_dir / folder).rglob("*.rs")):
            if path.stem != TEST_NAME:
                literals.update(dict.fromkeys(string_literals(path.read_text())))
    rows = ",\n".join(literals)
    return f"""{REPORT}
#[test]
fn iir_verify_corpus_report() {{
    let sources: &[&str] = &[
{rows}
    ];
    std::panic::set_hook(Box::new(|_| {{}}));
    let mut modules = Vec::new();
    let (mut panics, mut hangs) = (0, 0);
    for &source in sources {{
        // A literal that was never meant as a program can panic a front end,
        // overflow a small stack or loop. Each compile gets its own thread and
        // a time budget; a thread past it is abandoned.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {{
                let result = std::panic::catch_unwind(|| {package.replace('-', '_')}::compile_source(source, "m"));
                let _ = sender.send(result.map(|r| r.ok()));
            }})
            .expect("spawn");
        match receiver.recv_timeout(std::time::Duration::from_secs(2)) {{
            Ok(Ok(Some(module))) => modules.push((source.to_string(), module)),
            Ok(Ok(None)) => {{}}
            Ok(Err(_)) => {{
                panics += 1;
                if panics == 1 {{
                    println!("PANIC|{front_end}|{{:?}}", source.chars().take(70).collect::<String>());
                }}
            }}
            Err(_) => {{
                hangs += 1;
                println!("HANG|{front_end}|{{:?}}", source.chars().take(70).collect::<String>());
                // Abandoned threads keep running; stop before they pile up.
                if hangs == 4 {{
                    break;
                }}
            }}
        }}
    }}
    corpus_tally("{front_end}", &modules);
    println!("PANICS|{front_end}|{{panics}}|HANGS|{{hangs}}");
}}
"""


def matrix_test() -> str:
    """``lang_matrix.rs`` itself, plus a report over its program table."""
    source = (RUST / "lang-aot" / "tests" / "lang_matrix.rs").read_text()
    source = "\n".join(l for l in source.splitlines() if not l.startswith("//!"))
    return f"""{source}
{REPORT}
#[test]
fn iir_verify_corpus_report() {{
    let mut by_language: std::collections::BTreeMap<String, Vec<(String, interpreter_ir::IIRModule)>> =
        Default::default();
    for program in PROGRAMS {{
        match lang_aot::compile_source_to_iir_at(program.lang, program.release, program.src, "m") {{
            Ok(module) => by_language
                .entry(format!("matrix:{{:?}}", program.lang))
                .or_default()
                .push((program.src.to_string(), module)),
            Err(error) => println!("COMPILEFAIL|{{:?}}|{{error}}", program.lang),
        }}
    }}
    for (language, modules) in &by_language {{
        corpus_tally(language, modules);
    }}
}}
"""


def run_bounded(command: list[str]) -> tuple[int, str, str]:
    """Run ``command`` in the workspace, stopping it after the time budget.

    ``cargo`` starts the test binary as a child, which keeps the output pipes
    open. So the whole process group is killed, not only ``cargo``.
    """
    with subprocess.Popen(
        command, cwd=RUST, text=True, start_new_session=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        env={**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0"},
    ) as process:
        try:
            stdout, stderr = process.communicate(timeout=CARGO_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            stdout, stderr = process.communicate()
            return 1, stdout, f"{stderr}\ntimed out after {CARGO_TIMEOUT_SECONDS}s"
        except BaseException:
            os.killpg(process.pid, signal.SIGKILL)
            raise
    return process.returncode, stdout, stderr


def run(crate_dir: str, body: str) -> bool:
    """Write the test into ``crate_dir``, run it, and always remove it."""
    tests = RUST / crate_dir / "tests"
    created = not tests.exists()
    tests.mkdir(exist_ok=True)
    path = tests / f"{TEST_NAME}.rs"
    manifest = (RUST / crate_dir / "Cargo.toml").read_text()
    package = re.search(r'^name\s*=\s*"([^"]+)"', manifest, re.MULTILINE).group(1)
    try:
        path.write_text(body)
        returncode, stdout, stderr = run_bounded(
            ["cargo", "test", "-q", "-p", package, "--test", TEST_NAME, "--",
             "--exact", "iir_verify_corpus_report", "--nocapture"],
        )
    finally:
        path.unlink(missing_ok=True)
        if created:
            tests.rmdir()
    for line in stdout.splitlines():
        if line.startswith(("CORPUS|", "RULE|", "NAMES|", "PANIC|", "PANICS|", "HANG|", "COMPILEFAIL|")):
            print(line, flush=True)
    if returncode:
        print(f"ERROR|{crate_dir}|{stderr[-3000:]}", flush=True)
    return returncode == 0


def main() -> int:
    wanted = sys.argv[1:] or ["matrix", *FRONT_ENDS]
    ok = True
    for name in wanted:
        if name == "matrix":
            ok &= run("lang-aot", matrix_test())
        elif name in FRONT_ENDS:
            crate_dir = "twig-ir-compiler" if name == "twig" else f"{name}-iir-compiler"
            ok &= run(crate_dir, crate_test(name))
        else:
            sys.exit(f"unknown front end {name!r}; choose from matrix, {', '.join(FRONT_ENDS)}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())

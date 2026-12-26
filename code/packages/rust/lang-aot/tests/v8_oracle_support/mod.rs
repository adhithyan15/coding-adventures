//! # V8 as a second oracle for module validity (#23711)
//!
//! Our encoder, validator and executor are written together. When all three
//! type the same wrong number, every round trip passes: `struct.set` was
//! emitted as `0xFB 0x04`, our own machine ran it, and a real engine refused
//! the module. This module asks an engine we did not write.
//!
//! ```text
//!   compiled modules ──hex lines──> node: WebAssembly.validate ──> rejections
//! ```
//!
//! The process is reached through the narrow [`ScriptRunner`] contract, so the
//! protocol is testable with a fake and only the test itself chooses the real
//! `node`.

#![allow(dead_code)] // each test binary uses a subset of these items

use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Once;

/// What a script run produced.
pub struct ScriptOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Why the oracle could not give an answer. A rejected module is not an
/// error: it is the answer.
#[derive(Debug)]
pub enum OracleError {
    /// The engine is not installed. The only case that may be skipped.
    ToolMissing(String),
    /// The engine exists but could not be run or fed.
    Io(std::io::Error),
    /// The script failed.
    Failed { stderr: String },
    /// The script's answer does not have the expected shape, for instance
    /// because it stopped before judging every module.
    Protocol(String),
}

/// Run a JavaScript program with `stdin` on its standard input.
pub trait ScriptRunner {
    fn run(&self, script: &str, stdin: &[u8]) -> Result<ScriptOutput, OracleError>;
}

/// The real engine: a `node` executable, looked up on `PATH` if the name has
/// no directory.
pub struct NodeProcess {
    pub program: PathBuf,
}

impl ScriptRunner for NodeProcess {
    fn run(&self, script: &str, stdin: &[u8]) -> Result<ScriptOutput, OracleError> {
        let mut child = Command::new(&self.program)
            .arg("-e")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => OracleError::ToolMissing(self.program.display().to_string()),
                _ => OracleError::Io(error),
            })?;
        // The script reads all of its input before it writes anything, so
        // writing first cannot deadlock.
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(stdin).map_err(OracleError::Io)?;
        }
        let out = child.wait_with_output().map_err(OracleError::Io)?;
        Ok(ScriptOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// One line per module in, one line per rejection out, then `checked N`.
/// `validate` gives only a boolean, so the reason comes from compiling.
const SCRIPT: &str = r#"
const lines = require('fs').readFileSync(0, 'utf8').split('\n').filter(l => l.length);
lines.forEach((hex, i) => {
  const bytes = Buffer.from(hex, 'hex');
  if (WebAssembly.validate(bytes)) return;
  let why = 'rejected';
  try { new WebAssembly.Module(bytes); } catch (e) { why = e.message; }
  console.log(i + '\t' + why.replace(/\s+/g, ' '));
});
console.log('checked ' + lines.length);
"#;

/// A module the engine refused.
#[derive(Debug)]
pub struct Rejection {
    pub name: String,
    pub reason: String,
}

/// Ask the engine about every `(name, bytes)` pair and return the refusals.
pub fn rejections(
    runner: &dyn ScriptRunner,
    modules: &[(String, Vec<u8>)],
) -> Result<Vec<Rejection>, OracleError> {
    let mut input = String::new();
    for (name, bytes) in modules {
        // An empty line would be dropped and shift every later index.
        if bytes.is_empty() {
            return Err(OracleError::Protocol(format!("{name}: empty module")));
        }
        for byte in bytes {
            input.push_str(&format!("{byte:02x}"));
        }
        input.push('\n');
    }
    let out = runner.run(SCRIPT, input.as_bytes())?;
    if !out.success {
        return Err(OracleError::Failed { stderr: out.stderr });
    }
    let mut lines: Vec<&str> = out.stdout.lines().collect();
    let expected = format!("checked {}", modules.len());
    if lines.pop() != Some(expected.as_str()) {
        return Err(OracleError::Protocol(format!("missing `{expected}`: {}", out.stdout)));
    }
    lines
        .into_iter()
        .map(|line| {
            let parsed = line.split_once('\t').and_then(|(index, reason)| {
                let (name, _) = modules.get(index.parse::<usize>().ok()?)?;
                Some(Rejection { name: name.clone(), reason: reason.to_string() })
            });
            parsed.ok_or_else(|| OracleError::Protocol(format!("unreadable line: {line}")))
        })
        .collect()
}

/// Assert the engine accepts every module. Without the engine, say on `log`
/// that the test did not run (LANG110 SM41a) and return.
///
/// libtest has no run-time skip, and `eprintln!` is captured on a passing
/// test, so callers pass `std::io::stderr()` to be seen.
pub fn assert_all_valid(
    runner: &dyn ScriptRunner,
    log: &mut dyn Write,
    test: &str,
    modules: &[(String, Vec<u8>)],
) {
    match rejections(runner, modules) {
        Err(OracleError::ToolMissing(tool)) => {
            // A closed log must not turn a skip into a failure.
            let _ = log.write_all(format!("not-run (tool missing: {tool}): {test}\n").as_bytes());
        }
        Err(error) => panic!("{test}: the V8 oracle gave no answer: {error:?}"),
        Ok(refused) => {
            let shown: Vec<String> = refused.iter().take(10).map(|r| format!("{}: {}", r.name, r.reason)).collect();
            assert!(
                refused.is_empty(),
                "{test}: V8 rejected {} of {} modules; the first: {shown:#?}",
                refused.len(),
                modules.len()
            );
        }
    }
}

/// Check one module as it is emitted: `Err` carries the engine's reason for
/// refusing it, or why it gave no answer.
///
/// A test binary emits many modules, so a missing engine is logged once, the
/// first time, through `not_run`.
pub fn check_emitted(
    runner: &dyn ScriptRunner,
    log: &mut dyn Write,
    not_run: &Once,
    test: &str,
    bytes: &[u8],
) -> Result<(), String> {
    match rejections(runner, &[(test.to_string(), bytes.to_vec())]) {
        Ok(refused) => match refused.into_iter().next() {
            None => Ok(()),
            Some(rejection) => Err(rejection.reason),
        },
        Err(OracleError::ToolMissing(tool)) => {
            not_run.call_once(|| {
                let _ = log.write_all(format!("not-run (tool missing: {tool}): {test}\n").as_bytes());
            });
            Ok(())
        }
        Err(error) => Err(format!("the V8 oracle gave no answer: {error:?}")),
    }
}

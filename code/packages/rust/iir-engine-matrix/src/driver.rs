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
    vec![Box::new(Aarch64)]
}

/// `aarch64`: `twig-aot` compiles the module to a Mach-O executable which
/// runs as a subprocess; the exit code is the value, a signal is a crash.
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
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => return Outcome::Crashed(format!("tempdir: {e}")),
        };
        let exe = dir.path().join("matrix-case");
        if let Err(e) = twig_aot::compile_module_to_macos_executable(module, &exe) {
            return Outcome::Crashed(format!("aot refused: {e:?}"));
        }
        let mut child = match std::process::Command::new(&exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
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
                    return match status.code() {
                        Some(code) => Outcome::Value(i64::from(code)),
                        None => Outcome::Crashed("killed by a signal".to_string()),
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

//! LANG110 SM03a: the LLVM columns compile **one pinned triple**.
//!
//! `sim/llvm` and `real/clang` must be given the same text, so no harness may
//! put the host's triple in it. The real column then runs only where the host
//! can run that triple, and says so where it cannot (SM41a).
//!
//! | `clang -dumpmachine` | runs the pinned `x86_64-unknown-linux-gnu`? |
//! |----------------------|---------------------------------------------|
//! | `x86_64-pc-linux-gnu` | yes: only the vendor differs |
//! | `x86_64-linux-gnu` | yes: no vendor written |
//! | `aarch64-unknown-linux-gnu` | no: architecture |
//! | `x86_64-unknown-linux-musl` | no: environment |
//! | `x86_64-apple-darwin23.0.0` | no: system |

#![allow(dead_code)] // each test binary uses a subset of these helpers

use std::io::Write as _;
use std::process::Command;
use std::sync::OnceLock;

pub use llvm_ir_machine::PINNED_TRIPLE;

/// The tool a `not-run` line names.
pub const CLANG: &str = "clang for x86_64-linux-gnu";

/// Same architecture, system and environment; the vendor is ignored.
pub fn triple_is_compatible(dumpmachine: &str) -> bool {
    /// `arch-vendor-os-env`, or `arch-os-env` with the vendor left out.
    fn parts(triple: &str) -> Option<(&str, &str, &str)> {
        match triple.split('-').collect::<Vec<_>>()[..] {
            [arch, _, os, env] | [arch, os, env] => Some((arch, os, env)),
            _ => None,
        }
    }
    parts(dumpmachine.trim()).is_some_and(|host| Some(host) == parts(PINNED_TRIPLE))
}

/// Whether this host's `clang` can build and run the pinned triple. Asked
/// once per test process.
pub fn compatible_clang() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        // `clang` may default to a target this host cannot execute, so both
        // the system and the architecture of the host are asked too.
        cfg!(all(target_os = "linux", target_arch = "x86_64"))
            && Command::new("clang")
                .arg("-dumpmachine")
                .output()
                .is_ok_and(|o| o.status.success() && triple_is_compatible(&String::from_utf8_lossy(&o.stdout)))
    })
}

/// Say that a test did not run because a tool is absent (SM41a).
///
/// libtest has no run-time skip, so the test returns successfully. The line
/// goes straight to standard error: `eprintln!` is captured, and so hidden,
/// on a passing test.
pub fn report_not_run(tool: &str, test: &str) {
    let line = format!("not-run (tool missing: {tool}): {test}\n");
    // A closed standard error must not turn a skip into a failure.
    let _ = std::io::stderr().write_all(line.as_bytes());
}

//! Trusted candidate-free compiler API probe (VER35ac).
//!
//! Building this executable establishes no semantic property. The build adapter
//! exports its bytes without running them. A later, separately reviewed isolated
//! probe may stage the one fixed fixture below and observe this callback. There
//! is no caller-supplied source, command, environment or path in this program.

#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;

use rustc_driver::{Callbacks, Compilation};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::TyCtxt;
use rustc_span::def_id::CRATE_DEF_ID;

struct FixedProbe;

impl Callbacks for FixedProbe {
    fn after_analysis<'tcx>(&mut self, _compiler: &Compiler, tcx: TyCtxt<'tcx>) -> Compilation {
        // Local indices identify compiler definitions only within this invocation.
        // No ordinary span/body query is made on possibly incomplete anonymous
        // constants. Counting them is not executable-instance or effect closure.
        let mut count = 0_u32;
        for definition in tcx.iter_local_def_id() {
            assert!(count < 4096, "fixed definition observation exceeds budget");
            assert_eq!(definition.local_def_index.as_u32(), count);
            if count == 0 {
                assert_eq!(definition, CRATE_DEF_ID);
            }
            count += 1;
        }
        assert!(count > 0, "fixed observation omitted crate root");
        // This trusted tool is an application boundary in a separate sandbox:
        // it may write only its fixed bounded diagnostic under the noexec tmpfs.
        // The marker is unauthenticated and must never authorize a release.
        std::fs::write(
            "/out/fixed-driver-observation.txt",
            format!("ver35-fixed-driver-observation-v1\n{count}\n"),
        )
        .expect("fixed diagnostic write failed");
        Compilation::Stop
    }
}

fn main() -> std::process::ExitCode {
    // Ignore process arguments. Even this fixed fixture is accepted only by a
    // future explicitly staged isolated run; this build slice never executes us.
    let arguments: Vec<String> = [
        "ver35-fixed-driver",
        "--edition=2021",
        "--crate-name=ver35_fixed_driver_fixture",
        "--crate-type=rlib",
        "--emit=metadata",
        "--sysroot=/opt/rust",
        "-Copt-level=0",
        "-Cdebuginfo=0",
        "-Cpanic=abort",
        "-Cmetadata=ver35_fixture",
        "/input/fixed-driver-fixture.rs",
        "-o",
        "/out/fixed-driver-fixture.rmeta",
    ]
    .iter()
    .map(|argument| (*argument).to_owned())
    .collect();
    rustc_driver::catch_with_exit_code(|| {
        rustc_driver::run_compiler(&arguments, &mut FixedProbe);
    })
}

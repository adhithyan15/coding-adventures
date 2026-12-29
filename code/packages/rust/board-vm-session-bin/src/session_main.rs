//! The application boundary: this is the only place that touches the real
//! standard streams and process arguments.

use std::process::ExitCode;

fn main() -> ExitCode {
    let status = board_vm_session_bin::session_start::run(
        std::env::args().skip(1),
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    ExitCode::from(status)
}

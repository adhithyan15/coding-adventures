// =============================================================================
// grammar-tools — binary entry point
// =============================================================================
//
// This is the thin binary wrapper. All logic lives in lib.rs so it can be
// independently unit-tested without spawning a subprocess.

use std::env;
use std::process;

use cli_builder::utf8_args;
use grammar_tools_cli::run;

fn main() {
    // Not `args()`: that panics on an argument that is not UTF-8.
    let code = match utf8_args(env::args_os().enumerate().map(|(position, arg)| {
        arg.into_string()
            .map_err(|bad| (position, bad.to_string_lossy().into_owned()))
    })) {
        Ok(argv) => run(argv),
        // The same report and status `run` gives for its own parse errors.
        Err(error) => {
            eprintln!("Error: {error}");
            2
        }
    };
    process::exit(code);
}

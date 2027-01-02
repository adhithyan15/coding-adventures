//! The `ingotg1-render` binary: a thin wrapper over [`ingotg1_render::cli::run`].
//!
//! The arguments are the program's own (the program name is dropped), and the two streams are
//! the process's standard output and standard error. The exit code is the one `run` returns.

fn main() {
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    // `args_os`, not `args`: an argument that is not UTF-8 is a usage error (exit 2), not a panic.
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let Ok(args) = args else {
        use std::io::Write as _;
        let _ = writeln!(
            stderr.lock(),
            "ingotg1-render: an argument is not valid UTF-8"
        );
        std::process::exit(2);
    };
    let code = ingotg1_render::cli::run(&args, &mut stdout.lock(), &mut stderr.lock());
    std::process::exit(code);
}

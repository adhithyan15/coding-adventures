//! The `ingotg1-render` binary: a thin wrapper over [`ingotg1_render::cli::run`].
//!
//! The arguments are the program's own (the program name is dropped), and the two streams are
//! the process's standard output and standard error. The exit code is the one `run` returns.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let code = ingotg1_render::cli::run(&args, &mut stdout.lock(), &mut stderr.lock());
    std::process::exit(code);
}

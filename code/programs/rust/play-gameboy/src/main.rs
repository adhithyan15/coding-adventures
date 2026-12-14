//! Thin binary entry point for `play-gameboy` (Playable Shell 6).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut reader = stdin.lock();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    let code =
        play_gameboy::run_with_io(std::env::args_os().skip(1), &mut reader, &mut out, &mut err);
    std::process::exit(code);
}

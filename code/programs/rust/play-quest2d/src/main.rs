//! Binary entry point for `play-quest2d`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_quest2d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

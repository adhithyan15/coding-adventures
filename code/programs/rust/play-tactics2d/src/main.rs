//! Binary entry point for `play-tactics2d` (`ITEM-31b`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_tactics2d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

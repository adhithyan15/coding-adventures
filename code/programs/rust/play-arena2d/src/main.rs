//! Binary entry point for `play-arena2d` (`ITEM-35`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_arena2d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

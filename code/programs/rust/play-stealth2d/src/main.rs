//! Binary entry point for `play-stealth2d` (`ITEM-39`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_stealth2d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

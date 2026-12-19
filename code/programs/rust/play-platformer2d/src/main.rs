//! Binary entry point for `play-platformer2d` (`ITEM-31a`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_platformer2d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

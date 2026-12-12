//! Binary entry point for `play-arcade` (`ITEM-20`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_arcade::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

//! Unified launcher binary entry point for `play-3d` (`ITEM-23`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_3d::run_cli_stdio(std::env::args_os().skip(1));
    std::process::exit(code);
}

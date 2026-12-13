//! Dedicated Labyrinth 3D binary entry point (`play-labyrinth3d`, ITEM-23).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code = play_3d::run_cli_stdio_for(
        std::env::args_os().skip(1),
        play_3d::BinaryKind::Labyrinth3d,
    );
    std::process::exit(code);
}

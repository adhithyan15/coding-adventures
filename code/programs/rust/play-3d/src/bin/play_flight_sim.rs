//! Dedicated 6-DOF Flight Simulator binary entry point (`play-flight-sim`, ITEM-23).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

fn main() {
    let code =
        play_3d::run_cli_stdio_for(std::env::args_os().skip(1), play_3d::BinaryKind::FlightSim);
    std::process::exit(code);
}

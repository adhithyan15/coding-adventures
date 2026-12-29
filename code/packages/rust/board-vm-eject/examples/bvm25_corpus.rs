//! # What the fast form makes of the programs we have
//!
//! BVM25 sets limits (join depth, late targets, words per byte, jump reach)
//! before anyone has measured which real programs meet them. This tool
//! translates every program it can find and says, for each, whether it gets
//! an image, why not, and how close it came to the limits:
//!
//! ```text
//!   golden SDK modules (byte arrays in board-vm-host and board-vm-client)
//!   the BVM26 D1 sensor drivers' modules (their conformance transcripts)
//!   benchmark workloads (the ESP32 bench's toggle, mix, pulse)      ──> translate ──> one line each
//!   any module files named on the command line
//! ```
//!
//! There is no Python or TypeScript compiler to bytecode in this repository
//! (those SDKs are clients that send the host crate's modules), so the golden
//! modules stand for them.
//!
//! Run: `cargo run -p board-vm-eject --example bvm25_corpus [file.bvm ...]`

#[path = "../corpus/report.rs"]
mod report;

fn main() {
    let mut extra = Vec::new();
    for path in std::env::args().skip(1) {
        match std::fs::read(&path) {
            Ok(bytes) => extra.push((path, bytes)),
            Err(error) => {
                eprintln!("{path}: {error}");
                std::process::exit(1);
            }
        }
    }
    print!("{}", report::report(&extra));
}

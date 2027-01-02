//! Prints one source picture to standard output, for regenerating fixtures:
//!
//! ```sh
//! cargo run -q -p gallery-corpus --example source -- jpeg 33 29 > s.ppm
//! cargo run -q -p gallery-corpus --example source -- gif gif-ramp-16c-16x16 > s.pgm
//! cargo run -q -p gallery-corpus --example source -- list
//! ```

use std::io::Write;

use gallery_corpus::cases::{jpeg_matrix, GIF_CASES};
use gallery_corpus::sources::{gif_source, jpeg_source};

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let bytes = match args.as_slice() {
        ["list"] => {
            let jpeg = jpeg_matrix().into_iter().map(|c| {
                format!(
                    "{} {} {} {}",
                    c.id(),
                    c.width,
                    c.height,
                    c.cjpeg_args().join(" ")
                )
            });
            let gif = GIF_CASES
                .iter()
                .map(|c| format!("{} {} {}", c.id(), c.width, c.height));
            Some(
                jpeg.chain(gif)
                    .map(|l| l + "\n")
                    .collect::<String>()
                    .into_bytes(),
            )
        }
        ["jpeg", width, height] => width
            .parse()
            .ok()
            .zip(height.parse().ok())
            .and_then(|(w, h)| jpeg_source(w, h)),
        ["gif", id] => GIF_CASES
            .iter()
            .find(|c| c.id() == *id)
            .and_then(|&c| gif_source(c)),
        _ => None,
    };
    match bytes.map(|b| std::io::stdout().write_all(&b)) {
        Some(Ok(())) => std::process::ExitCode::SUCCESS,
        _ => std::process::ExitCode::FAILURE,
    }
}

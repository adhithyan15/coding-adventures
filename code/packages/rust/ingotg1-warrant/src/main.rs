//! `ingotg1-warrant gen` prints the receipt; `ingotg1-warrant check` regenerates it and
//! compares it with the committed `receipts/machine.txt`. The program opens no file: the
//! committed receipt and the document are compiled in, and `gen` is redirected by the shell:
//!
//! ```text
//!   cargo run --release -p ingotg1-warrant -- gen > ingotg1-warrant/receipts/machine.txt
//! ```

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["gen"] => ingotg1_warrant::generate().map(|text| print!("{text}")),
        ["check"] => ingotg1_warrant::check(ingotg1_warrant::RECEIPT)
            .map(|()| println!("receipts/machine.txt is current")),
        _ => {
            eprintln!("usage: ingotg1-warrant gen|check");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:?}");
            ExitCode::FAILURE
        }
    }
}

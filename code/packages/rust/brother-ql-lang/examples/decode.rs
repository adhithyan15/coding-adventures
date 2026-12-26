//! Lists the commands in a captured QL job. Payloads are never printed.
//!
//! ```text
//! cargo run -p brother-ql-lang --example decode -- capture.bin
//! cargo run -p brother-ql-lang --example decode < capture.bin
//! ```
//!
//! The example is an application: it owns the file access the library has not.

use std::io::{Read, Write};

use brother_ql_lang::{table, TABLE};
use command_stream::listing::Listing;
use command_stream::stream::{Mode, StreamParser};
use command_stream::Error;

/// Enough for a long job; a longer listing says it was cut.
const LISTING_LIMIT: usize = 4 << 20;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input: Box<dyn Read> = match std::env::args_os().nth(1) {
        Some(path) => Box::new(std::fs::File::open(path)?),
        None => Box::new(std::io::stdin()),
    };
    let mut parser = StreamParser::new(&TABLE, Mode::Lenient, table::LIMITS);
    let mut listing = Listing::new(LISTING_LIMIT);
    let mut sink = |e: command_stream::stream::Event<'_>| -> Result<(), Error> {
        TABLE.describe(&e, &mut listing);
        Ok(())
    };
    let mut chunk = [0u8; 4096];
    loop {
        let n = input.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        parser
            .push(&chunk[..n], &mut sink)
            .map_err(|e| e.to_string())?;
    }
    parser.finish(&mut sink).map_err(|e| e.to_string())?;
    std::io::stdout().write_all(listing.as_str().as_bytes())?;
    Ok(())
}

//! Lists descriptors from a file or standard input. Strings show only their
//! length, so a serial number is not printed.
//!
//! ```text
//! cargo run -p usb-wire --example decode -- configuration descriptors.bin
//! ```
//!
//! The first argument is `device`, `configuration`, `bos` or `setup`.

use std::io::{Read, Write};

use command_stream::listing::Listing;

/// More than any descriptor set this crate accepts.
const INPUT_LIMIT: u64 = 8192;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let what = args
        .next()
        .ok_or("say device, configuration, bos or setup")?;
    let input: Box<dyn Read> = match args.next() {
        Some(path) => Box::new(std::fs::File::open(path)?),
        None => Box::new(std::io::stdin()),
    };
    let mut bytes = Vec::new();
    input.take(INPUT_LIMIT).read_to_end(&mut bytes)?;
    let mut out = Listing::new(1 << 16);
    let record = |record: &command_stream::record::Record, out: &mut Listing| {
        record
            .parse_exact(&bytes)
            .map(|values| record.describe(&values, out))
    };
    let tree = |schema: &usb_wire::Schema, out: &mut Listing| {
        schema.parse(&bytes).map(|tree| schema.describe(&tree, out))
    };
    match what.to_str() {
        Some("device") => record(&usb_wire::descriptors::DEVICE, &mut out),
        Some("setup") => record(&usb_wire::SETUP, &mut out),
        Some("configuration") => usb_wire::parse_configuration_tolerant(&bytes)
            .map(|nodes| usb_wire::descriptors::TOLERANT.describe(&nodes, &mut out)),
        Some("bos") => tree(&usb_wire::descriptors::BOS, &mut out),
        _ => return Err("say device, configuration, bos or setup".into()),
    }
    .map_err(|e| e.to_string())?;
    let mut stdout = std::io::stdout();
    stdout.write_all(out.as_str().as_bytes())?;
    stdout.write_all(b"\n")?;
    Ok(())
}

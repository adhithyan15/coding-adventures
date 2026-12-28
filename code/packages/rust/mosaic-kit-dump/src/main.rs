//! `mosaic-kit-dump <directory>`: write the kernel dump files into an existing
//! directory. This file is the program boundary: the one place that knows the
//! output path and touches the filesystem.

#![forbid(unsafe_code)]

use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(directory), None) = (args.next(), args.next()) else {
        return Err("usage: mosaic-kit-dump <existing output directory>".into());
    };
    let directory = PathBuf::from(directory);
    // Everything is rendered before anything is written.
    for (name, contents) in mosaic_kit_dump::dump_files()? {
        std::fs::write(directory.join(name), contents)?;
    }
    Ok(())
}

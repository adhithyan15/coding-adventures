//! `ingotg1-tt-package gen|check [--out DIR]`, and for a sync
//! `gen --source-commit HEX --source-ref REF`; see the library documentation.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use ingotg1_tt_package::provenance::Stamp;
use ingotg1_tt_package::{check, default_out, gen, Failed};

fn usage() -> Failed {
    Failed(
        "usage: ingotg1-tt-package check [--out DIR] | gen [--out DIR] \
         [--source-commit HEX --source-ref REF]"
            .to_string(),
    )
}

/// `--flag value` pairs only; anything else is a usage error.  The source flags belong to
/// `gen` and come together.
fn flags(cmd: &str, args: &[String]) -> Result<(PathBuf, Stamp), Failed> {
    let mut out = default_out();
    let (mut commit, mut reference) = (None, None);
    let mut it = args.iter();
    while let Some(f) = it.next() {
        let v = it.next().ok_or_else(usage)?;
        match f.as_str() {
            "--out" => out = PathBuf::from(v),
            "--source-commit" if cmd == "gen" => commit = Some(v.as_str()),
            "--source-ref" if cmd == "gen" => reference = Some(v.as_str()),
            _ => return Err(usage()),
        }
    }
    let stamp = match (commit, reference) {
        (None, None) => Stamp::default(),
        (Some(c), Some(r)) => Stamp::new(c, r)?,
        _ => return Err(usage()),
    };
    Ok((out, stamp))
}

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    let (out, stamp) = flags(cmd, rest)?;
    match cmd.as_str() {
        "gen" => {
            let names = gen(&out, &stamp)?;
            println!("wrote {} files under {}", names.len(), out.display());
        }
        "check" => {
            let lines = check(&out)?;
            println!("ok: {} files match what gen writes", lines.len());
        }
        _ => return Err(usage()),
    }
    Ok(())
}

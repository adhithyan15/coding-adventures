//! `ingot4-tt-package gen|check [--golden DIR] [--out DIR]`; see the library documentation.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use ingot4_tt_package::{check, default_golden, default_out, gen, Failed};

fn usage() -> Failed {
    Failed("usage: ingot4-tt-package gen|check [--golden DIR] [--out DIR]".to_string())
}

/// `--flag value` pairs only; anything else is a usage error.
fn flags(args: &[String]) -> Result<(PathBuf, PathBuf), Failed> {
    let (mut golden, mut out) = (default_golden(), default_out());
    let mut it = args.iter();
    while let Some(f) = it.next() {
        let v = PathBuf::from(it.next().ok_or_else(usage)?);
        match f.as_str() {
            "--golden" => golden = v,
            "--out" => out = v,
            _ => return Err(usage()),
        }
    }
    Ok((golden, out))
}

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    let (golden, out) = flags(rest)?;
    match cmd.as_str() {
        "gen" => {
            let names = gen(&golden, &out)?;
            println!("wrote {} files under {}", names.len(), out.display());
        }
        "check" => {
            let lines = check(&golden, &out)?;
            println!("ok: {} files match what gen writes", lines.len());
        }
        _ => return Err(usage()),
    }
    Ok(())
}

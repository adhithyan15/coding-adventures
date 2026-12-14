//! `hnl-verilog-votes gen|record|check|list`; see the library documentation.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use hnl_verilog_votes::cli::default_results;
use hnl_verilog_votes::{check, gen, list, record_results, Failed};

fn usage() -> Failed {
    Failed(
        "usage: hnl-verilog-votes gen --out DIR | record --work DIR [--results DIR] | check [--results DIR] | list"
            .to_string(),
    )
}

/// `--flag value` pairs only; anything else is a usage error.
fn flags(args: &[String], allowed: &[&str]) -> Result<Vec<(String, PathBuf)>, Failed> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(f) = it.next() {
        let v = it.next().ok_or_else(usage)?;
        if !allowed.contains(&f.as_str()) {
            return Err(usage());
        }
        out.push((f.clone(), PathBuf::from(v)));
    }
    Ok(out)
}

fn find(fl: &[(String, PathBuf)], name: &str) -> Option<PathBuf> {
    fl.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    match cmd.as_str() {
        "gen" => {
            let fl = flags(rest, &["--out"])?;
            let out = find(&fl, "--out").ok_or_else(usage)?;
            let names = gen(&out)?;
            println!("wrote {} designs", names.len());
        }
        "record" => {
            let fl = flags(rest, &["--work", "--results"])?;
            let work = find(&fl, "--work").ok_or_else(usage)?;
            let results = find(&fl, "--results").unwrap_or_else(default_results);
            for l in record_results(&work, &results)? {
                println!("{l}");
            }
        }
        "check" => {
            let fl = flags(rest, &["--results"])?;
            let results = find(&fl, "--results").unwrap_or_else(default_results);
            for l in check(&results)? {
                println!("{l}");
            }
        }
        "list" => {
            for n in list()? {
                println!("{n}");
            }
        }
        _ => return Err(usage()),
    }
    Ok(())
}

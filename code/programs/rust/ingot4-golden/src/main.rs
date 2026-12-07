//! `ingot4-golden gen|check [--dir DIR]`.  A thin shell over the library: parse
//! arguments, open the [`DirStore`], print the report, set the exit status.

#![forbid(unsafe_code)]

use ingot4_golden::{check, generate, DirStore, GoldenError};
use std::path::PathBuf;
use std::process::ExitCode;

/// The default data directory, derived from the manifest directory without a
/// `..` component: `<repo>/code/specs/data/ingot4/golden`.
fn default_dir() -> PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // manifest = <repo>/code/programs/rust/ingot4-golden; the third ancestor is <repo>/code.
    let code = manifest.ancestors().nth(3).unwrap_or(manifest);
    code.join("specs/data/ingot4/golden")
}

fn run(args: &[String]) -> Result<(), GoldenError> {
    let usage = || GoldenError::Usage("ingot4-golden gen|check [--dir DIR]".to_string());
    let (cmd, rest) = args.split_first().ok_or_else(usage)?;
    let dir = match rest {
        [] => default_dir(),
        [flag, dir] if flag == "--dir" => PathBuf::from(dir),
        _ => return Err(usage()),
    };
    let mut store = DirStore::new(dir)?;
    match cmd.as_str() {
        "gen" => {
            for file in generate(&mut store)? {
                println!("wrote {file}");
            }
            Ok(())
        }
        "check" => {
            for l in check(&store)? {
                println!(
                    "ok {:<4} {:>3} bytes {:>4} steps, both oracles agree",
                    l.name, l.bytes, l.steps
                );
            }
            Ok(())
        }
        _ => Err(usage()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

//! `ingot4-golden gen|check [--dir DIR]`.  A thin shell over the library: parse
//! arguments, open the [`DirStore`], print the report, set the exit status.
//!
//! * `gen`   writes `<name>.expect.json` for every program and `U1.hex`; the committed Nib
//!   `<name>.hex` images are inputs (produced by `nib-compiler`) and are never rewritten.
//! * `check` fails on any drift in the generated files and on a non-canonical Nib `.hex`.

#![forbid(unsafe_code)]

use ingot4_golden::{check, generate, printable, DirStore, GoldenError};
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
                    "ok {:<4} {:>3} bytes {:>4} steps, simulator + gate-level + netlist (W=8, W=12) agree",
                    l.name, l.bytes, l.steps
                );
            }
            Ok(())
        }
        _ => Err(usage()),
    }
}

/// Replace the default panic hook.  The decoder's and assembler's panics are caught and
/// turned into errors, but the default hook prints each panic to stderr
/// *first*, with the payload text as std or the dependency wrote it.  That
/// text can quote hostile input, so it goes through [`printable`] too, rather
/// than relying on how a given std version formats its slice panics.
fn quiet_panics() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let text = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("unknown panic");
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        eprintln!("note: panic at {}: {}", printable(&at), printable(text));
    }));
}

fn main() -> ExitCode {
    quiet_panics();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

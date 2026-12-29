//! The program starts no process.
//!
//! `required_capabilities.json` declares `proc:exec` only because the analyzer
//! files `std::process::ExitCode` under it, and it matches a capability by
//! category and action. So a `Command` added here would pass the analyzer.
//! This test is what refuses it: in the program's sources, `process` may be
//! named only as `process::ExitCode`.

use std::path::Path;

/// The lines of `source` that reach into `std::process` for anything but
/// `ExitCode`. Comment lines are prose and are skipped.
fn offences(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| {
            let in_word = |c: char| c.is_alphanumeric() || c == '_';
            line.match_indices("process").any(|(at, word)| {
                let starts = !line[..at].ends_with(in_word);
                let rest = &line[at + word.len()..];
                starts && !rest.starts_with(in_word) && !rest.starts_with("::ExitCode")
            })
        })
        .collect()
}

#[test]
fn the_program_names_nothing_in_process_but_the_exit_code() {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut read = 0;
    for entry in std::fs::read_dir(sources).unwrap() {
        let path = entry.unwrap().path();
        // A directory would hide sources from this loop: fail on one.
        let source = std::fs::read_to_string(&path).unwrap();
        assert_eq!(offences(&source), Vec::<&str>::new(), "{}", path.display());
        read += 1;
    }
    assert!(read >= 3, "found only {read} sources");
}

#[test]
fn the_check_refuses_each_way_of_reaching_a_command() {
    for refused in [
        "use std::process::Command;",
        "use std::process::{Command, ExitCode};",
        "use std::process;",
        "use std::process as p;",
        "use std::{io, process};",
        "    std::process::Command::new(\"sh\");",
        "std::process::exit(1)",
    ] {
        assert_eq!(offences(refused), [refused]);
    }
    for allowed in [
        "use std::process::ExitCode;",
        "//! the process arguments",
        "let processed = 1;",
    ] {
        assert!(offences(allowed).is_empty(), "{allowed}");
    }
}

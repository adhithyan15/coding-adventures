//! # The `warrant-machine` command line
//!
//! ```text
//!   warrant-machine gen   <doc.warrant>     write <doc>.receipt
//!   warrant-machine check <doc.warrant>     recompute it and compare
//! ```
//!
//! Exit 0: passed. Exit 1: a diagnostic. Exit 2: a bad command line.
//!
//! This module reaches no file itself: it takes a [`DocumentStore`], the narrow interface the
//! binary implements (VER04y 9.1, and the repository's host-service rule).

use crate::diag::Diagnostic;
use crate::limits::DischargeLimits;
use crate::receipt::{generate, verify_receipt, Generated, HEADER};

/// The two things a `gen` or `check` needs of its host.
pub trait DocumentStore {
    /// The bytes at `path`, or `None` if nothing is there. An error for a symlink or anything
    /// that is not a regular file, and for one over the size bound.
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
    /// Replace the file at `path` atomically (write beside it, then rename). Never through a
    /// symlink or over anything but a regular file.
    fn replace(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
}

/// What a run prints.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The exit status.
    pub code: u8,
    /// Standard output.
    pub out: String,
    /// Standard error.
    pub err: String,
}

const USAGE: &str = "usage: warrant-machine <gen|check> <document.warrant>";

/// `<dir>/<stem>.receipt` for `<dir>/<stem>.warrant`, and the stem.
pub fn receipt_path(document: &str) -> Result<(String, &str), Diagnostic> {
    let base = document.rsplit(['/', '\\']).next().unwrap_or(document);
    let stem = base
        .strip_suffix(".warrant")
        .ok_or_else(|| Diagnostic::new("usage", "the document name must end in `.warrant`"))?;
    crate::receipt::check_stem(stem)?;
    let dir = &document[..document.len() - base.len()];
    Ok((format!("{dir}{stem}.receipt"), stem))
}

fn report(generated: &Generated, verb: &str, receipt: &str) -> String {
    let mut out = String::new();
    for (name, r) in &generated.claims {
        out.push_str(&format!(
            "claim {name}: rung {}, rows {}\n  label: {}\n  assumes: {}\n",
            format!("{:?}", r.rung).to_lowercase(),
            r.rows.len(),
            r.label,
            r.assumptions.join(" ")
        ));
    }
    out.push_str(&format!("{verb} {receipt}\n"));
    out
}

fn go(args: &[String], store: &dyn DocumentStore) -> Result<String, Diagnostic> {
    let io = |e: String| Diagnostic::new("io", e);
    let [verb, document] = args else {
        return Err(Diagnostic::new("usage", USAGE));
    };
    if verb != "gen" && verb != "check" {
        return Err(Diagnostic::new("usage", USAGE));
    }
    let (receipt, stem) = receipt_path(document)?;
    let bytes = store
        .read(document)
        .map_err(io)?
        .ok_or_else(|| Diagnostic::new("io", format!("{document}: no such file")))?;
    let limits = DischargeLimits::default();
    let committed = store.read(&receipt).map_err(io)?;
    if verb == "check" {
        let committed =
            committed.ok_or_else(|| Diagnostic::new("receipt", format!("{receipt} is missing")))?;
        let generated = verify_receipt(&bytes, stem, &committed, &limits)?;
        return Ok(report(&generated, "checked against", &receipt));
    }
    if let Some(old) = &committed {
        if old.split(|&b| b == b'\n').next() != Some(HEADER.as_bytes()) {
            return Err(Diagnostic::new(
                "receipt",
                format!("{receipt} is not a receipt: refusing to overwrite it"),
            ));
        }
    }
    let generated = generate(&bytes, stem, &limits)?;
    store
        .replace(&receipt, generated.text.as_bytes())
        .map_err(io)?;
    Ok(report(&generated, "wrote", &receipt))
}

/// Run the command line `args` (without the program name).
pub fn run(args: &[String], store: &dyn DocumentStore) -> Outcome {
    match go(args, store) {
        Ok(out) => Outcome {
            code: 0,
            out,
            err: String::new(),
        },
        Err(d) => Outcome {
            code: if d.code == "usage" { 2 } else { 1 },
            out: String::new(),
            err: format!("{d}\n"),
        },
    }
}

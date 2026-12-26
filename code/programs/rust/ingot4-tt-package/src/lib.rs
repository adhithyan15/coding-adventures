//! # ingot4-tt-package: the Tiny Tapeout package for Ingot-4
//!
//! PF46 section 14 says what a Tiny Tapeout submission needs.  This program
//! writes all of it, laid out exactly like the root of a Tiny Tapeout project
//! repository, under `package/`:
//!
//! ```text
//!   package/
//!   ├── info.yaml                       title, pins, clock, tiles (provisional), sources
//!   ├── LICENSE                         MIT (copyright holder: the owner)
//!   ├── docs/info.md                    how it works, pin table, how to run, evidence words
//!   ├── src/
//!   │   ├── ingot4_top_w8.v             the core, written by hnl-verilog (== the committed golden)
//!   │   └── tt_um_adhithyan15_ingot4.v  the Tiny Tapeout top: pin map + reset synchronizer
//!   ├── test/
//!   │   ├── Makefile                    iverilog + vvp; RTL by default, GATES=yes for the netlist
//!   │   ├── tb.v                        the Verilog-2001 testbench (writes results.xml itself)
//!   │   └── G1.hex G1.exp ... U1.*      program image and expected final state, per golden program
//!   └── .github/workflows/test.yaml     the template's test job without the Python steps
//! ```
//!
//! ```text
//!   code/specs/data/ingot4/golden/*.expect.json, *.hex  (input, never edited here)
//!   ingot4_netlist::build_top(8) --hnl-verilog-->  src/ingot4_top_w8.v
//!                         |
//!        gen:   write every file under package/
//!        check: build the same files in memory; fail on any missing, stray
//!               or different file (byte for byte).  No external tool.
//! ```
//!
//! | Module | Role |
//! |---|---|
//! | [`corpus`] | read the golden programs and their expected final states |
//! | [`testpin`] | the two `TEST`-pin programs, expectation from the ISA model |
//! | [`wrapper`] | the core's Verilog and the `tt_um_adhithyan15_ingot4` wrapper |
//! | [`tb`] | the testbench |
//! | [`files`] | the fixed files: `info.yaml`, `docs/info.md`, `LICENSE`, Makefile, workflow |
//! | [`safe_fs`] | size-capped reads, writes by temporary file and rename |
//!
//! The local tool runs (Icarus, Verilator, Yosys) are described in the README;
//! CI has none of them, so `check` is what CI runs.

#![forbid(unsafe_code)]

pub mod corpus;
pub mod files;
pub mod safe_fs;
pub mod tb;
pub mod testpin;
pub mod wrapper;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Why a command failed: text, printed as is.
pub struct Failed(pub String);

impl std::fmt::Debug for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for Failed {
    fn from(s: String) -> Self {
        Failed(s)
    }
}

/// The default golden-corpus directory, relative to this crate.
pub fn default_golden() -> PathBuf {
    PathBuf::from("../../../specs/data/ingot4/golden")
}

/// The default package directory, relative to this crate.
pub fn default_out() -> PathBuf {
    PathBuf::from("package")
}

/// Every file of the package: `(path relative to the package root, bytes)`,
/// in a fixed order.
pub fn package(golden: &Path) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    let mut programs = corpus::load(golden)?;
    programs.extend(testpin::programs()?);
    let mut v: Vec<(String, String)> = vec![
        ("info.yaml".into(), files::INFO_YAML.into()),
        ("LICENSE".into(), files::LICENSE.into()),
        ("docs/info.md".into(), files::INFO_MD.into()),
        ("src/ingot4_top_w8.v".into(), wrapper::core_verilog()?),
        (
            "src/tt_um_adhithyan15_ingot4.v".into(),
            wrapper::wrapper_verilog(),
        ),
        ("test/Makefile".into(), files::makefile()),
        ("test/tb.v".into(), tb::testbench(&programs)),
        (
            ".github/workflows/test.yaml".into(),
            files::TEST_YAML.into(),
        ),
    ];
    for p in &programs {
        v.push((format!("test/{}.hex", p.name), p.hex_text()));
        v.push((format!("test/{}.exp", p.name), p.exp_text()));
    }
    Ok(v.into_iter().map(|(n, t)| (n, t.into_bytes())).collect())
}

/// Every regular file under `root`, as `/`-separated relative paths, sorted.
/// A symlink anywhere is an error (nothing here follows one).
fn walk(root: &Path, rel: &str, out: &mut Vec<String>) -> Result<(), Failed> {
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let rd =
        fs::read_dir(&dir).map_err(|e| Failed(format!("cannot list {}: {e}", dir.display())))?;
    for ent in rd {
        let ent = ent.map_err(|e| Failed(format!("cannot list {}: {e}", dir.display())))?;
        let name = ent.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let ty = ent
            .file_type()
            .map_err(|e| Failed(format!("cannot stat {r}: {e}")))?;
        if ty.is_symlink() {
            return Err(Failed(format!("{r}: a symlink in the package")));
        } else if ty.is_dir() {
            walk(root, &r, out)?;
        } else {
            out.push(r);
        }
    }
    out.sort();
    Ok(())
}

/// What a local `make` leaves in `test/`: not part of the package, ignored by
/// `check` (and by git, see `.gitignore`).
fn is_build_output(path: &str) -> bool {
    path == "test/results.xml" || path.starts_with("test/sim_build/")
}

/// Refuse a symlink at any level below `out` on the way to the file `name`, the
/// file included (levels that do not exist yet are fine: `gen` creates real ones).
fn refuse_symlinks(out: &Path, name: &str) -> Result<(), Failed> {
    let mut path = out.to_path_buf();
    for part in name.split('/') {
        path.push(part);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(Failed(format!("{}: refusing a symlink", path.display())));
        }
    }
    Ok(())
}

/// `gen`: write the package under `out` (created if needed).  Returns the
/// paths written.  Nothing is written through a symlink: one that is there
/// already is refused, and one planted afterwards is replaced, not followed
/// ([`safe_fs::write_atomic`]).
pub fn gen(golden: &Path, out: &Path) -> Result<Vec<String>, Failed> {
    if fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Failed(format!("{}: refusing a symlink", out.display())));
    }
    let files = package(golden)?;
    let mut names = Vec::new();
    for (name, bytes) in files {
        let path = out.join(&name);
        refuse_symlinks(out, &name)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| Failed(format!("cannot create {}: {e}", parent.display())))?;
        }
        safe_fs::write_atomic(&path, &bytes)
            .map_err(|e| Failed(format!("cannot write {name}: {e}")))?;
        names.push(name);
    }
    Ok(names)
}

/// `check`: regenerate in memory and compare with `out`.  Fails on a missing,
/// stray or different file; returns one line per file checked.
pub fn check(golden: &Path, out: &Path) -> Result<Vec<String>, Failed> {
    // The walk comes first: it refuses a symlink anywhere before a file is read.
    let mut have = Vec::new();
    walk(out, "", &mut have).map_err(|e| Failed(format!("package directory: {}", e.0)))?;
    let want = package(golden)?;
    let mut problems = Vec::new();
    let mut lines = Vec::new();
    for (name, bytes) in &want {
        match safe_fs::read_capped(&out.join(name)) {
            Ok(got) if &got == bytes => lines.push(format!("ok {name}")),
            Ok(_) => problems.push(format!("{name}: differs from what gen writes")),
            Err(e) if e.kind() == ErrorKind::NotFound => problems.push(format!("{name}: missing")),
            Err(e) => problems.push(format!("{name}: cannot read: {e}")),
        }
    }
    for h in have {
        if is_build_output(&h) {
            continue;
        }
        if !want.iter().any(|(n, _)| *n == h) {
            problems.push(format!("{h}: not a file of the package"));
        }
    }
    if problems.is_empty() {
        Ok(lines)
    } else {
        problems.push("rerun: cargo run -- gen".to_string());
        Err(Failed(problems.join("\n")))
    }
}

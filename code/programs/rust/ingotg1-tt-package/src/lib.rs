//! # ingotg1-tt-package: the Tiny Tapeout package for Ingot-G1
//!
//! GPU00 slice G1-13.  This program writes the files of a Tiny Tapeout project repository for
//! Ingot-G1, laid out as its root, under `package/`:
//!
//! ```text
//!   package/
//!   ├── info.yaml                          title, pins, clock, tiles (provisional), sources
//!   ├── LICENSE                            MIT
//!   ├── PROVENANCE, PROVENANCE.sha256      where it came from; the hash of every other file
//!   ├── docs/info.md                       how it works, pins, how to test, evidence words
//!   ├── src/ingot_g1_core.v                the chip, written by hnl-verilog
//!   ├── src/tt_um_adhithyan15_ingot_g1.v   the top: a reset synchronizer around it
//!   ├── test/tb.v, Makefile                Icarus testbench, no Python
//!   ├── test/s3.*, s5.*                    shader ROM and expected pins, from the Rust model
//!   ├── checks/                            lint.sh, synth.sh, regen.sh, verilator-allowed.txt
//!   └── .github/workflows/                 test.yaml, checks.yaml
//! ```
//!
//! ```text
//!   build_top(4, 8) --hnl-verilog-->  src/ingot_g1_core.v
//!   closed-form colours + VGA timing  -->  test/*.lines, *.idx      (never read the netlist)
//!
//!        gen:   write every file under package/
//!        check: build the same files in memory; fail on any missing, stray
//!               or different file (byte for byte).  No external tool.
//! ```
//!
//! | Module | Role |
//! |---|---|
//! | [`model`] | what the pins must show, clock by clock |
//! | [`scenes`] | which shaders and frames the testbench replays |
//! | [`wrapper`] | the core's Verilog and the wrapper |
//! | [`tb`] | the testbench |
//! | [`files`] | the fixed files |
//! | [`provenance`] | `PROVENANCE` and the hashes |
//! | [`safe_fs`] | size-capped reads, writes by temporary file and rename |

#![forbid(unsafe_code)]

pub mod files;
pub mod model;
pub mod provenance;
pub mod safe_fs;
pub mod scenes;
pub mod tb;
pub mod wrapper;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use provenance::Stamp;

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

/// The default package directory, relative to this crate.
pub fn default_out() -> PathBuf {
    PathBuf::from("package")
}

/// Every file of the package: `(path relative to the package root, bytes)`, in a fixed order.
/// `PROVENANCE` and `PROVENANCE.sha256` come last; the latter hashes all the others but itself
/// and `PROVENANCE`.
pub fn package(stamp: &Stamp) -> Result<Vec<(String, Vec<u8>)>, Failed> {
    let mut v: Vec<(String, String)> = vec![
        ("info.yaml".into(), files::INFO_YAML.into()),
        ("LICENSE".into(), files::LICENSE.into()),
        ("docs/info.md".into(), files::INFO_MD.into()),
        ("src/ingot_g1_core.v".into(), wrapper::core_verilog()?),
        (
            format!("src/{}.v", wrapper::TOP_MODULE),
            wrapper::wrapper_verilog(),
        ),
        ("test/Makefile".into(), files::makefile()),
        ("test/tb.v".into(), tb::testbench(&scenes::SCENES)),
        (
            ".github/workflows/test.yaml".into(),
            files::TEST_YAML.into(),
        ),
        (
            ".github/workflows/checks.yaml".into(),
            files::CHECKS_YAML.into(),
        ),
        ("checks/lint.sh".into(), files::LINT_SH.into()),
        ("checks/synth.sh".into(), files::SYNTH_SH.into()),
        ("checks/regen.sh".into(), files::REGEN_SH.into()),
        (
            "checks/verilator-allowed.txt".into(),
            files::VERILATOR_ALLOWED.into(),
        ),
    ];
    for s in scenes::SCENES {
        let n = s.name();
        let vectors = s.vectors();
        v.push((format!("test/{n}.hex"), s.rom_text()));
        v.push((format!("test/{n}.lines"), vectors.lines_text()));
        v.push((format!("test/{n}.idx"), vectors.index_text()));
    }
    let mut out: Vec<(String, Vec<u8>)> = v.into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    let hashes = provenance::hashes(&out);
    out.push(("PROVENANCE".into(), stamp.render().into_bytes()));
    out.push(("PROVENANCE.sha256".into(), hashes.into_bytes()));
    Ok(out)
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

/// Refuse a symlink at any level below `out` on the way to the file `name`, the file
/// included (levels that do not exist yet are fine: `gen` creates real ones).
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
pub fn gen(out: &Path, stamp: &Stamp) -> Result<Vec<String>, Failed> {
    if fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Failed(format!("{}: refusing a symlink", out.display())));
    }
    let mut names = Vec::new();
    for (name, bytes) in package(stamp)? {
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
/// stray or different file; returns one line per file checked.  The source stamp is taken
/// from the `PROVENANCE` on disk when it is well formed.
pub fn check(out: &Path) -> Result<Vec<String>, Failed> {
    let mut have = Vec::new();
    walk(out, "", &mut have).map_err(|e| Failed(format!("package directory: {}", e.0)))?;
    let stamp = safe_fs::read_capped_text(&out.join("PROVENANCE"))
        .map(|t| Stamp::read(&t))
        .unwrap_or_default();
    let want = package(&stamp)?;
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
        if !is_build_output(&h) && !want.iter().any(|(n, _)| *n == h) {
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

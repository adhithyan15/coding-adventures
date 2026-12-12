//! A throwaway repository for the tests.
//!
//! Each test builds `<tmp>/code/packages/rust/<package>` trees and `<tmp>/code/specs`, with
//! the **real** `vos-sched-contract` package copied in and a fixture implementation (or
//! several) from `tests/fixtures/impls`.  Nothing is written inside the real repository.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use vos_link::Outcome;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub const MKLINK_JUNCTION_COMMAND: &str = concat!(
    "\"mklink /J \"%VOS_JUNCTION_LINK%\" \"%VOS_JUNCTION_TARGET%\"",
    "\""
);

/// Normalize only recognized Windows verbatim drive/UNC paths for the `cmd`
/// test command, rejecting unsupported namespaces and shell metacharacters.
#[cfg(windows)]
pub fn cmd_junction_path(path: &Path) -> Result<PathBuf, &'static str> {
    let text = path.to_str().ok_or("cmd path is not valid UTF-8")?;
    let normalized = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            rest.to_string()
        } else {
            return Err("unexpected Windows namespace for cmd");
        }
    } else {
        if text.starts_with(r"\\.\") || text.starts_with(r"\??\") {
            return Err("unexpected Windows namespace for cmd");
        }
        text.to_string()
    };
    if normalized.contains('"') || normalized.chars().any(char::is_control) {
        return Err("cmd path contains a quote or control character");
    }
    let bytes = normalized.as_bytes();
    let drive_rooted =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let unc_rooted = normalized.starts_with(r"\\")
        && !normalized.starts_with(r"\\?\")
        && !normalized.starts_with(r"\\.\");
    if !drive_rooted && !unc_rooted {
        return Err("cmd path is not a drive-rooted or UNC path");
    }
    Ok(PathBuf::from(normalized))
}

pub struct Repo {
    pub root: PathBuf,
}

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), dest).unwrap();
        }
    }
}

impl Repo {
    /// An empty repository with the real scheduler contract package.
    pub fn new(label: &str) -> Repo {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base =
            std::env::temp_dir().join(format!("vos-link-test-{}-{n}-{label}", std::process::id()));
        // `create_dir` fails if the name exists: a test never reuses (or deletes) a
        // directory it did not make.  The name carries the pid, a counter and the clock.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = base.with_file_name(format!(
            "{}-{nanos}",
            base.file_name().unwrap().to_string_lossy()
        ));
        fs::create_dir(&base).expect("a fresh unique test directory");
        let root = base.canonicalize().unwrap();
        fs::create_dir_all(root.join("code/specs")).unwrap();
        let real = here().join("../../../packages/rust/vos-sched-contract");
        let dest = root.join("code/packages/rust/vos-sched-contract");
        fs::create_dir_all(dest.join("warrant")).unwrap();
        for f in ["vos.toml", "contract.vos"] {
            fs::copy(real.join(f), dest.join(f)).unwrap();
        }
        // The whole `warrant/` tree, recursively: it holds `mutants/` since VOS-039b-1.
        copy_dir(&real.join("warrant"), &dest.join("warrant"));
        // And `src/`, the Rust half of CK10 (the enums are compared with the Warrant variants).
        copy_dir(&real.join("src"), &dest.join("src"));
        Repo { root }
    }

    /// An empty repository (no contract package at all), for the contract-check tests.
    pub fn empty(label: &str) -> Repo {
        let r = Repo::new(label);
        fs::remove_dir_all(r.root.join("code/packages/rust/vos-sched-contract")).unwrap();
        r
    }

    /// Copy the toy contract fixture `tests/fixtures/contracts/<name>` into the repository.
    pub fn add_contract_fixture(&self, name: &str) {
        copy_dir(
            &here().join("tests/fixtures/contracts").join(name),
            &self.root.join("code/packages/rust").join(name),
        );
    }

    /// A repository with one fixture implementation.
    pub fn with(label: &str, fixture: &str) -> Repo {
        let r = Repo::new(label);
        r.add_fixture(fixture);
        r
    }

    pub fn add_fixture(&self, name: &str) {
        copy_dir(
            &here().join("tests/fixtures/impls").join(name),
            &self.root.join("code/packages/rust").join(name),
        );
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn pkg(&self, name: &str) -> PathBuf {
        self.root.join("code/packages/rust").join(name)
    }

    pub fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        let p = self.path(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }

    pub fn doc(&self, name: &str) -> String {
        self.read(&format!("code/specs/{name}.warrant"))
    }

    /// Replace `from` by `to` once in a file, asserting that it was there.
    pub fn edit(&self, rel: &str, from: &str, to: &str) {
        let s = self.read(rel);
        assert!(s.contains(from), "{rel} has no {from:?}");
        self.write(rel, s.replacen(from, to, 1));
    }

    pub fn gen(&self, name: &str) -> Outcome {
        vos_link::gen_doc(&self.pkg(name), None).expect("a verdict")
    }

    pub fn check(&self, name: &str) -> Outcome {
        vos_link::check_doc(&self.pkg(name), None).expect("a verdict")
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn codes(o: &Outcome) -> Vec<&'static str> {
    o.findings.iter().map(|f| f.code).collect()
}

pub fn show(o: &Outcome) -> String {
    o.findings
        .iter()
        .map(|f| f.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The tier names carried, for assertions.
pub fn carried(o: &Outcome) -> Vec<&'static str> {
    o.carries.iter().map(|t| t.name()).collect()
}

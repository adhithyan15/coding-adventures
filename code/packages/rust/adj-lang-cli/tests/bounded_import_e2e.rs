//! `import` reads are bounded and regular-file only (ADJ-OVERVIEW, "Reading
//! imported files").
#![cfg(unix)]

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

use adj_lang::ImportProvider;
use adj_lang_cli::{FsProvider, MAX_IMPORT_BYTES};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Run the CLI, killing it if it blocks. Returns `(finished, success, stdout)`.
fn run(program: &Path) -> (bool, bool, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(program)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn adj-lang-cli");
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().expect("poll child").is_none() {
        if Instant::now() > deadline {
            child.kill().expect("kill blocked child");
            child.wait().expect("reap child");
            return (false, false, String::new());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().expect("collect output");
    (
        true,
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

/// The provider as the binaries build it: rooted at the canonical directory.
fn provider(dir: &Path) -> (FsProvider, std::path::PathBuf) {
    let root = std::fs::canonicalize(dir).unwrap();
    (FsProvider { root: root.clone() }, root)
}

#[test]
fn importing_a_fifo_is_refused_without_blocking() {
    let dir = scratch("fifo");
    let status = Command::new("mkfifo")
        .arg(dir.join("pipe.adj"))
        .status()
        .expect("run mkfifo");
    assert!(status.success());
    std::fs::write(dir.join("case.adj"), "import \"pipe.adj\"\n").unwrap();

    let (finished, success, out) = run(&dir.join("case.adj"));
    assert!(finished, "the CLI blocked on a FIFO");
    assert!(!success, "{out}");
    assert!(out.contains("is not a regular file"), "{out}");
}

#[test]
fn a_file_over_the_cap_is_refused() {
    let dir = scratch("oversize");
    let (provider, root) = provider(dir.as_ref());
    let cap = MAX_IMPORT_BYTES as usize;

    std::fs::write(root.join("at.adj"), " ".repeat(cap)).unwrap();
    let at = provider.load(root.join("at.adj").to_str().unwrap());
    assert_eq!(at.map(|text| text.len()), Ok(cap));

    std::fs::write(root.join("over.adj"), " ".repeat(cap + 1)).unwrap();
    let over = provider
        .load(root.join("over.adj").to_str().unwrap())
        .unwrap_err();
    assert!(over.contains("larger than the"), "{over}");

    std::fs::write(root.join("case.adj"), "import \"over.adj\"\n").unwrap();
    let (finished, success, out) = run(&root.join("case.adj"));
    assert!(finished && !success && out.contains("larger than"), "{out}");
}

#[test]
fn a_symlink_inside_the_root_is_followed() {
    let dir = scratch("link_inside");
    std::fs::write(dir.join("real.adj"), "observe wet\n").unwrap();
    std::os::unix::fs::symlink("real.adj", dir.join("link.adj")).unwrap();
    std::fs::write(dir.join("case.adj"), "import \"link.adj\"\n? wet\n").unwrap();

    let (finished, success, out) = run(&dir.join("case.adj"));
    assert!(finished && success, "{out}");
}

#[test]
fn a_symlink_out_of_the_root_is_refused() {
    let outside = scratch("link_outside");
    std::fs::write(outside.join("secret.adj"), "observe wet\n").unwrap();
    let dir = scratch("link_escape");
    std::os::unix::fs::symlink(outside.join("secret.adj"), dir.join("link.adj")).unwrap();
    std::fs::write(dir.join("case.adj"), "import \"link.adj\"\n").unwrap();

    let (finished, success, out) = run(&dir.join("case.adj"));
    assert!(finished && !success, "{out}");
    assert!(out.contains("escapes the import root"), "{out}");
}

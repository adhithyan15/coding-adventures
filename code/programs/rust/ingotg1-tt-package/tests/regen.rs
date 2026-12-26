//! `checks/regen.sh` run as the Tiny Tapeout repository runs it, against a
//! stand-in for the source repository (git's `url.insteadOf`, so the script is
//! unmodified) and a stand-in `cargo` that records that it was reached.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use ingotg1_tt_package::files;

const REPO: &str = "https://github.com/adhithyan15/coding-adventures";
const GENERATOR: &str = "code/programs/rust/ingotg1-tt-package";

/// A command that sees no configuration of the machine it runs on.
fn quiet(program: &str, dir: &Path) -> Command {
    let mut c = Command::new(program);
    c.current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@invalid");
    c
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = quiet("git", dir).args(args).output().unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

fn commit(origin: &Path, file: &str) -> String {
    let path = origin.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "x\n").unwrap();
    git(origin, &["add", "."]);
    git(origin, &["commit", "-q", "-m", file]);
    git(origin, &["rev-parse", "HEAD"])
}

struct Sandbox {
    root: PathBuf,
    origin: PathBuf,
    package: PathBuf,
    /// A commit on `main` that is not its tip (the normal state after a sync).
    merged: String,
    /// A commit of a `claude/` branch that never reached `main`.
    unmerged: String,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("regen-{name}"));
        let _ = fs::remove_dir_all(&root);
        let origin = root.join("origin");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q"]);
        git(&origin, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        git(
            &origin,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        commit(&origin, "code/packages/rust/a");
        let merged = commit(&origin, &format!("{GENERATOR}/Cargo.toml"));
        commit(&origin, "code/packages/rust/b");
        git(&origin, &["checkout", "-q", "-b", "claude/x"]);
        let unmerged = commit(&origin, "code/packages/rust/c");
        git(&origin, &["checkout", "-q", "main"]);

        let package = root.join("tt");
        fs::create_dir_all(package.join("checks")).unwrap();
        fs::create_dir_all(package.join("src")).unwrap();
        fs::write(package.join("checks/regen.sh"), files::REGEN_SH).unwrap();
        fs::write(package.join("src/a.v"), "module a; endmodule\n").unwrap();
        fs::write(
            package.join("PROVENANCE.sha256"),
            format!("{}  src/a.v\n", "0".repeat(64)),
        )
        .unwrap();

        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(
            bin.join("cargo"),
            "#!/bin/sh\necho \"$*\" > \"$CARGO_LOG\"\n",
        )
        .unwrap();
        fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();

        let s = Sandbox {
            root,
            origin,
            package,
            merged,
            unmerged,
        };
        s.stamp(&s.merged, "main");
        s
    }

    fn stamp(&self, commit: &str, reference: &str) {
        fs::write(
            self.package.join("PROVENANCE"),
            format!(
                "source_repository={REPO}\nsource_commit={commit}\nsource_ref={reference}\n\
                 generator={GENERATOR}\n"
            ),
        )
        .unwrap();
    }

    /// Exit status and output of the script, and whether it reached `cargo`.
    fn run(&self) -> (bool, String, bool) {
        let log = self.root.join("cargo.log");
        let _ = fs::remove_file(&log);
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let o = quiet("bash", &self.package)
            .arg("checks/regen.sh")
            .env("PATH", path)
            .env("CARGO_LOG", &log)
            // The old opt-out: it must no longer turn a failure into a pass.
            .env("REGEN_REQUIRED", "0")
            .env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!("url.file://{}.insteadOf", self.origin.display()),
            )
            .env("GIT_CONFIG_VALUE_0", REPO)
            .output()
            .unwrap();
        let text = [o.stdout, o.stderr].concat();
        (
            o.status.success(),
            String::from_utf8_lossy(&text).into_owned(),
            log.exists(),
        )
    }

    fn refused(&self, why: &str) {
        let (ok, text, ran) = self.run();
        assert!(!ok && !ran, "{why}: {text}");
        assert!(text.contains(why), "{why}: {text}");
    }
}

#[test]
fn a_commit_on_main_is_regenerated() {
    let s = Sandbox::new("normal");
    let (ok, text, ran) = s.run();
    assert!(ok && ran, "{text}");
    assert!(text.contains("regen: ok"), "{text}");
    let log = fs::read_to_string(s.root.join("cargo.log")).unwrap();
    assert!(log.starts_with("run --locked -q -- check --out "), "{log}");
}

#[test]
fn a_commit_that_cannot_be_checked_fails() {
    let s = Sandbox::new("closed");
    s.stamp(&"1".repeat(40), "main");
    s.refused("is not fetchable");
    s.stamp(&s.unmerged, "main");
    s.refused("is not on main");
    s.stamp(&s.unmerged, "claude/x");
    s.refused("source_ref must be main");
    s.stamp("OWNER-TODO", "OWNER-TODO");
    s.refused("bad source_commit");
    s.stamp(&s.merged, "main");
    fs::remove_dir_all(&s.origin).unwrap();
    s.refused("is not fetchable");
}

#[test]
fn links_and_non_files_are_refused() {
    let s = Sandbox::new("links");
    let outside = s.root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("a.v"), "module a; endmodule\n").unwrap();

    let listed = s.package.join("src/a.v");
    fs::remove_file(&listed).unwrap();
    symlink(outside.join("a.v"), &listed).unwrap();
    s.refused("src/a.v is missing, a symlink or not a regular file");
    fs::remove_file(&listed).unwrap();
    fs::create_dir(&listed).unwrap();
    s.refused("src/a.v is missing, a symlink or not a regular file");

    fs::remove_dir_all(s.package.join("src")).unwrap();
    symlink(&outside, s.package.join("src")).unwrap();
    s.refused("src/a.v is missing, a symlink or not a regular file");

    for name in ["PROVENANCE", "PROVENANCE.sha256"] {
        let path = s.package.join(name);
        let kept = outside.join(name);
        fs::rename(&path, &kept).unwrap();
        symlink(&kept, &path).unwrap();
        s.refused(&format!(
            "{name} is missing, a symlink or not a regular file"
        ));
        fs::remove_file(&path).unwrap();
        fs::rename(&kept, &path).unwrap();
    }
}

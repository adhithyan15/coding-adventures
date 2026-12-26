//! The command line front of the contract gate, and the only place in the
//! crate that touches a host: it lends the library one directory to read and
//! asks `git` what a manifest looked like at the merge base.
//!
//! ```text
//!   mosaic-warrant-gate --package <dir> [--base <ref>] [--require-base]   one package (its BUILD)
//!   mosaic-warrant-gate --pilots <repo>                  the three pilots
//!   mosaic-warrant-gate --reconcile <repo>               the full-main-build pass
//! ```
//!
//! Exit status: 0 nothing found, 1 findings, 2 the command could not be run.
//! Skipped checks are printed as "not run". With `--require-base`, a package
//! that has adopted `[contracts]` fails when any of its checks was not run.

#![forbid(unsafe_code)]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use mosaic_warrant_gate::{
    check_package, check_pilots, reconcile, BaseError, BaseRevision, Entry, ReadError, Report,
    SourceTree,
};

/// How long one `git` call may take, unless `--git-timeout-ms` says otherwise.
const GIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Variables that would redirect or reinterpret what `git` reads. Every
/// `GIT_CONFIG*` variable is removed too.
const REMOVED_FROM_GIT: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
];
/// Most bytes of a `git` answer that are kept.
const MAX_GIT_OUTPUT: u64 = 1024 * 1024;

/// A directory on disk, read only. Relative paths without `..` only, and a
/// symbolic link is refused: a source file is a file.
struct DiskTree {
    root: PathBuf,
}

impl DiskTree {
    fn path(&self, relative: &str) -> Result<PathBuf, ReadError> {
        let safe = !relative.starts_with('/')
            && !relative.contains('\\')
            && relative.split('/').all(|c| c != "..");
        if !safe {
            return Err(ReadError::Unreadable);
        }
        // A linked directory on the way would lead out of the root just as a
        // linked file would, so every step is looked at.
        let mut full = self.root.clone();
        for part in relative.split('/').filter(|p| !p.is_empty() && *p != ".") {
            full.push(part);
            if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(ReadError::Unreadable);
            }
        }
        Ok(full)
    }
}

fn read_error(e: &std::io::Error) -> ReadError {
    if e.kind() == std::io::ErrorKind::NotFound {
        ReadError::NotFound
    } else {
        ReadError::Unreadable
    }
}

impl SourceTree for DiskTree {
    fn read(&self, path: &str, max: usize) -> Result<Vec<u8>, ReadError> {
        let path = self.path(path)?;
        // Look before opening, so a FIFO or a device is never opened.
        let meta = fs::symlink_metadata(&path).map_err(|e| read_error(&e))?;
        if !meta.is_file() {
            return Err(ReadError::Unreadable);
        }
        let file = fs::File::open(&path).map_err(|e| read_error(&e))?;
        let mut bytes = Vec::new();
        file.take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ReadError::Unreadable)?;
        if bytes.len() > max {
            return Err(ReadError::TooLarge);
        }
        Ok(bytes)
    }

    fn list(&self, dir: &str) -> Result<Vec<Entry>, ReadError> {
        let dir = self.path(dir)?;
        let mut out = Vec::new();
        for entry in fs::read_dir(dir).map_err(|e| read_error(&e))? {
            let entry = entry.map_err(|e| read_error(&e))?;
            let kind = entry.file_type().map_err(|e| read_error(&e))?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| ReadError::Unreadable)?;
            out.push(Entry {
                name,
                is_dir: kind.is_dir(),
            });
        }
        Ok(out)
    }
}

/// The package as `git` has it at the merge base of `reference` and `HEAD`.
struct GitBase {
    reference: String,
    root: PathBuf,
    timeout: Duration,
}

impl GitBase {
    /// Run one `git` command, bounded in time and output.
    fn git(&self, args: &[&str]) -> Result<String, BaseError> {
        let fail = |why: String| BaseError(format!("git {}: {why}", args.first().unwrap_or(&"")));
        let mut command = Command::new("git");
        // What the repository holds is asked of the repository at `root`, not
        // of whatever the caller's environment points git at.
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            if REMOVED_FROM_GIT.contains(&text.as_ref()) || text.starts_with("GIT_CONFIG") {
                command.env_remove(&name);
            }
        }
        let mut child = command
            .arg("--no-replace-objects")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| fail(e.to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| fail("no output pipe".into()))?;
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = stdout.take(MAX_GIT_OUTPUT + 1).read_to_end(&mut bytes);
            let _ = send.send(read.map(|_| bytes));
        });
        let deadline = Instant::now() + self.timeout;
        let bytes = match receive.recv_timeout(self.timeout) {
            Ok(Ok(bytes)) if bytes.len() as u64 <= MAX_GIT_OUTPUT => bytes,
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(fail(match other {
                    Err(_) => "timed out".into(),
                    Ok(Err(e)) => e.to_string(),
                    Ok(Ok(_)) => "too much output".into(),
                }));
            }
        };
        loop {
            match child.try_wait().map_err(|e| fail(e.to_string()))? {
                Some(status) if status.success() => break,
                Some(status) => return Err(fail(format!("failed ({status})"))),
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(fail("timed out".into()));
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        String::from_utf8(bytes).map_err(|_| fail("output is not UTF-8".into()))
    }
}

impl BaseRevision for GitBase {
    fn manifest(&self, package_dir: &str) -> Result<Option<String>, BaseError> {
        debug_assert!(package_dir.is_empty(), "the tree is rooted at the package");
        // The reference is an argument to git, never a flag.
        if self.reference.starts_with('-') {
            return Err(BaseError(
                "the base reference may not start with `-`".into(),
            ));
        }
        let base = self.git(&["merge-base", "--end-of-options", &self.reference, "HEAD"])?;
        let base = base.trim();
        if base.len() < 40 || !base.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BaseError("git merge-base printed no commit".into()));
        }
        let prefix = self.git(&["rev-parse", "--show-prefix"])?;
        let path = format!("{}mosaic-package.toml", prefix.trim_end_matches('\n'));
        // An empty listing means the package did not exist; a failure of git
        // is an error and never read as "did not exist".
        if self
            .git(&["ls-tree", "--full-tree", "--name-only", base, "--", &path])?
            .trim()
            .is_empty()
        {
            return Ok(None);
        }
        self.git(&["cat-file", "blob", &format!("{base}:{path}")])
            .map(Some)
    }
}

const USAGE: &str =
    "usage: mosaic-warrant-gate --package <dir> [--base <ref>] [--require-base] [--git-timeout-ms <n>]
       mosaic-warrant-gate --pilots <repo-root>
       mosaic-warrant-gate --reconcile <repo-root>";

/// The report, and whether a check this run was required to make was skipped.
fn run(args: &[String]) -> Result<(Report, bool), String> {
    let mut args = args.iter();
    let mode = args.next().ok_or("no mode given")?.as_str();
    let dir = args.next().ok_or("no directory given")?;
    let mut base = None;
    let mut timeout = GIT_TIMEOUT;
    let mut require_base = false;
    while let Some(flag) = args.next() {
        if flag == "--require-base" && mode == "--package" {
            require_base = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--base" if mode == "--package" => base = Some(value.clone()),
            "--git-timeout-ms" if mode == "--package" => {
                timeout = Duration::from_millis(value.parse().map_err(|_| "not a number")?);
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if !Path::new(dir).is_dir() {
        return Err(format!("{dir} is not a directory"));
    }
    let tree = DiskTree {
        root: PathBuf::from(dir),
    };
    let report = match mode {
        "--package" => {
            let git = base.map(|reference| GitBase {
                reference,
                root: tree.root.clone(),
                timeout,
            });
            Ok(check_package(
                &tree,
                "",
                git.as_ref().map(|g| g as &dyn BaseRevision),
            ))
        }
        "--pilots" => Ok(check_pilots(&tree)),
        "--reconcile" => Ok(reconcile(&tree)),
        _ => Err(format!("unknown mode {mode}")),
    }?;
    let skipped = require_base && report.adopted && !report.not_run.is_empty();
    Ok((report, skipped))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok((report, skipped)) => {
            for line in &report.not_run {
                println!("{line}");
            }
            for name in &report.checked {
                println!("checked {name}");
            }
            for d in &report.diagnostics {
                println!("{d}");
            }
            println!(
                "{} contract(s) checked, {} finding(s)",
                report.checked.len(),
                report.diagnostics.len()
            );
            if skipped {
                println!("a required check was not run (--require-base)");
            }
            if report.passed() && !skipped {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(why) => {
            eprintln!("{why}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

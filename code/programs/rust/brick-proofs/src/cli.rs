//! # The command line
//!
//! ```text
//! brick-proofs gen                                         write receipts/<brick>.txt and brick-versions.lock
//! brick-proofs check                                       regenerate everything, compare byte for byte
//! brick-proofs conform [--brick <name>] [--versions-base <file> | --versions-base-git <ref>] [--require-versions-base]
//! brick-proofs conform --chip <bricks.lock>                the chip's side (module digests: the registered modules)
//! brick-proofs index [--check]                             rewrite or check the generated indexes
//! ```
//!
//! Run from the program directory (`code/programs/rust/brick-proofs`), like the other proofs
//! programs.  Exit 0: everything passed.  Exit 1: a finding (a stale receipt, a failed `conform` row,
//! a stale index).  Exit 2: bad arguments or an unreadable, unwritable or oversized file.
//!
//! `check` never trusts the committed file: it regenerates the receipt in memory (re-running the SAT
//! miters, the DRAT checks, the enumerations and the controls) and compares text.

use crate::bricks;
use crate::chip::{conform_chip, registered_modules};
use crate::conform::{check_indexes, conform_among, Ctx, Reason};
use crate::git;
use crate::index::{self, Kind};
use crate::io;
use crate::kit::{self, BrickProof};
use brick_kit::{check_versions, parse_versions, render_versions};
use std::io::Write;
use std::path::PathBuf;

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// Write every receipt and the versions table.
    Gen,
    /// Regenerate and compare.
    Check,
    /// The brick-side checklist, for one brick or all of them.
    Conform {
        /// `--brick`.
        brick: Option<String>,
        /// `--versions-base`: the table at the merge base.
        versions_base: Option<PathBuf>,
        /// `--versions-base-git`: a git reference whose merge base with `HEAD` holds the table.
        versions_git: Option<String>,
        /// `--require-versions-base`: the bump rule must be decided; `pending` is exit 1.
        require_base: bool,
    },
    /// The chip side, for the lock at this path.
    ConformChip(PathBuf),
    /// Rewrite the generated indexes.
    Index,
    /// Check the generated indexes.
    IndexCheck,
}

/// Parse the arguments after the program name; `None` is a usage error.
pub fn parse(args: &[String]) -> Option<Cmd> {
    let (verb, rest) = args.split_first()?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    match (verb.as_str(), rest.as_slice()) {
        ("gen", []) => Some(Cmd::Gen),
        ("check", []) => Some(Cmd::Check),
        ("index", []) => Some(Cmd::Index),
        ("index", ["--check"]) => Some(Cmd::IndexCheck),
        ("conform", ["--chip", lock]) => Some(Cmd::ConformChip(PathBuf::from(lock))),
        ("conform", flags) => {
            let (mut brick, mut base, mut git_ref, mut require) = (None, None, None, false);
            let mut it = flags.iter();
            while let Some(f) = it.next() {
                if *f == "--require-versions-base" && !require {
                    require = true;
                    continue;
                }
                let v = it.next()?;
                match *f {
                    "--brick" if brick.is_none() => brick = Some(v.to_string()),
                    "--versions-base" if base.is_none() && git_ref.is_none() => {
                        base = Some(PathBuf::from(v))
                    }
                    "--versions-base-git" if base.is_none() && git_ref.is_none() => {
                        git_ref = Some(v.to_string())
                    }
                    _ => return None,
                }
            }
            Some(Cmd::Conform {
                brick,
                versions_base: base,
                versions_git: git_ref,
                require_base: require,
            })
        }
        _ => None,
    }
}

/// The result of a command: exit code, lines for standard output, lines for standard error.
pub type Outcome = (u8, Vec<String>, Vec<String>);

fn refused(e: impl Into<String>) -> Outcome {
    (2, vec![], vec![e.into()])
}

fn finding(e: impl Into<String>) -> Outcome {
    (1, vec![], vec![e.into()])
}

/// The current `brick-versions.lock` rows of `bricks`: each registered parameter set's module
/// digest (the whole registry, so cross-brick module-name clashes are refused here too).
pub fn current_rows(bricks: &[Box<dyn BrickProof>]) -> Result<Vec<brick_kit::VersionRow>, String> {
    let refs: Vec<&dyn BrickProof> = bricks.iter().map(|b| b.as_ref()).collect();
    let registry = kit::registry(&refs).map_err(|e| format!("registration: {e}"))?;
    let digests = registered_modules(bricks);
    registry
        .version_rows(&|m| digests.iter().find(|(n, _)| n == m).map(|(_, d)| d.clone()))
        .map_err(|e| format!("the versions table: {e}"))
}

/// Run a command on `bricks` with the files of `ctx`.
pub fn run_with(cmd: &Cmd, bricks: &[Box<dyn BrickProof>], ctx: &Ctx) -> Outcome {
    match cmd {
        Cmd::Gen => gen(bricks, ctx),
        Cmd::Check => check(bricks, ctx),
        Cmd::Conform {
            brick,
            versions_base,
            versions_git,
            require_base,
        } => conform_cmd(
            bricks,
            ctx,
            brick.as_deref(),
            versions_base.as_deref(),
            versions_git.as_deref(),
            *require_base,
        ),
        Cmd::ConformChip(lock) => chip_cmd(bricks, ctx, lock),
        Cmd::Index => index_cmd(ctx, true),
        Cmd::IndexCheck => index_cmd(ctx, false),
    }
}

/// Run a command on the real bricks in the current directory.
pub fn run(cmd: &Cmd) -> Outcome {
    run_with(cmd, &bricks::all(), &Ctx::new(PathBuf::from(".")))
}

fn gen(bricks: &[Box<dyn BrickProof>], ctx: &Ctx) -> Outcome {
    let mut out = Vec::new();
    for b in bricks {
        let text = match kit::receipt(b.as_ref(), None) {
            Ok(t) => t,
            Err(f) => return finding(format!("{}: {f}", b.name())),
        };
        if let Err(e) = io::write_file(&ctx.receipt_path(b.name()), &text) {
            return refused(e);
        }
        out.push(format!("wrote {}", io::show(&ctx.receipt_path(b.name()))));
    }
    let table =
        match current_rows(bricks).and_then(|r| render_versions(&r).map_err(|e| e.to_string())) {
            Ok(t) => t,
            Err(e) => return finding(e),
        };
    if let Err(e) = io::write_file(&ctx.versions_path(), &table) {
        return refused(e);
    }
    out.push(format!("wrote {}", io::show(&ctx.versions_path())));
    (0, out, vec![])
}

fn check(bricks: &[Box<dyn BrickProof>], ctx: &Ctx) -> Outcome {
    let mut out = Vec::new();
    for b in bricks {
        let committed = match io::read_text(&ctx.receipt_path(b.name())) {
            Ok(t) => t,
            Err(e) => return refused(e),
        };
        let text = match kit::receipt(b.as_ref(), None) {
            Ok(t) => t,
            Err(f) => return finding(format!("{}: {f}", b.name())),
        };
        if let Err(f) = hw_proof::compare(&committed, &text) {
            return finding(format!("{}: {f}", b.name()));
        }
        out.push(format!(
            "{} is current",
            io::show(&ctx.receipt_path(b.name()))
        ));
    }
    let table = match io::read_file(&ctx.versions_path()) {
        Ok(t) => t,
        Err(e) => return refused(e),
    };
    let verdict = parse_versions(&table)
        .map_err(|e| e.to_string())
        .and_then(|rows| {
            current_rows(bricks)
                .and_then(|now| check_versions(&rows, &now).map_err(|e| e.to_string()))
        });
    match verdict {
        Ok(()) => {
            out.push(format!("{} is current", io::show(&ctx.versions_path())));
            (0, out, vec![])
        }
        Err(e) => finding(format!("brick-versions.lock: {e}")),
    }
}

fn conform_cmd(
    bricks: &[Box<dyn BrickProof>],
    ctx: &Ctx,
    only: Option<&str>,
    base: Option<&std::path::Path>,
    git_ref: Option<&str>,
    require_base: bool,
) -> Outcome {
    let mut ctx = ctx.clone();
    // Why the bump rule is not decided in this run, if it is not.
    let mut bump_pending = Some("pass --versions-base or --versions-base-git".to_string());
    if let Some(p) = base {
        if let Err(e) = io::validate_user_path(p) {
            return refused(e);
        }
        match io::read_text(p) {
            Ok(t) => {
                ctx.versions_base = Some(t);
                bump_pending = None;
            }
            Err(e) => return refused(e),
        }
    }
    if let Some(r) = git_ref {
        match git::base_lock(&ctx.program_dir, r) {
            Ok(git::Base::Text(t)) => {
                ctx.versions_base = Some(t);
                bump_pending = None;
            }
            Ok(git::Base::Pending(why)) => bump_pending = Some(why),
            Err(e) => return refused(e),
        }
    }
    let selected: Vec<&dyn BrickProof> = bricks
        .iter()
        .map(|b| b.as_ref())
        .filter(|b| only.is_none_or(|n| b.name() == n))
        .collect();
    if let Some(n) = only {
        if selected.is_empty() {
            return refused(format!("no brick named {n}"));
        }
    }
    // The registry is built from every registered brick, not from the selected ones.
    let all: Vec<&dyn BrickProof> = bricks.iter().map(|b| b.as_ref()).collect();
    let index_failures = check_indexes(&ctx);
    let reports: Vec<_> = selected
        .iter()
        .map(|b| conform_among(*b, &all, &ctx))
        .collect();
    let mut out = Vec::new();
    let mut failed = !index_failures.is_empty();
    for f in &index_failures {
        out.push(format!("conform: FAIL {f}"));
    }
    match bump_pending {
        Some(why) if require_base => {
            out.push(format!(
                "conform: FAIL bump-rule-undecided: the bump rule against the merge-base table cannot be decided ({why}), and --require-versions-base is set"
            ));
            failed = true;
        }
        Some(why) => out.push(format!(
            "conform: pending: the bump rule against the merge-base table ({why})"
        )),
        None => {
            out.push("conform: checked: the bump rule against the merge-base table".to_string())
        }
    }
    for r in &reports {
        out.extend(r.lines());
        failed |= !r.validated();
    }
    (u8::from(failed), out, vec![])
}

fn chip_cmd(bricks: &[Box<dyn BrickProof>], ctx: &Ctx, lock: &std::path::Path) -> Outcome {
    if let Err(e) = io::validate_user_path(lock) {
        return refused(e);
    }
    let bytes = match io::read_file(lock) {
        Ok(b) => b,
        Err(e) => return refused(e),
    };
    let modules = registered_modules(bricks);
    let sha = |m: &str| modules.iter().find(|(n, _)| n == m).map(|(_, d)| d.clone());
    let report = conform_chip(bricks, ctx, &bytes, &sha);
    let mut out = vec![
        "conform --chip: pending: the chip netlist (module digests are the registered modules; a chip's own program passes its own)".to_string(),
    ];
    out.extend(report.cite_lines.iter().cloned());
    for f in &report.failures {
        out.push(format!("conform --chip: FAIL {f}"));
    }
    out.push(format!(
        "conform --chip: {}",
        if report.conforms() {
            "conforms"
        } else {
            "does NOT conform"
        }
    ));
    (u8::from(!report.conforms()), out, vec![])
}

fn index_cmd(ctx: &Ctx, rewrite: bool) -> Outcome {
    if !rewrite {
        let found: Vec<Reason> = check_indexes(ctx);
        return if found.is_empty() {
            (0, vec!["the indexes are current".to_string()], vec![])
        } else {
            (
                1,
                vec![],
                found.iter().map(|f| format!("conform: FAIL {f}")).collect(),
            )
        };
    }
    let sites = [
        (Kind::Bricks, ctx.program_dir.join("src").join("bricks")),
        (
            Kind::Models,
            ctx.packages_root
                .join("brick-models")
                .join("src")
                .join("models"),
        ),
    ];
    let mut out = Vec::new();
    for (kind, dir) in sites {
        let names = match io::list_files(&dir)
            .and_then(|f| index::modules_of(&f).map_err(|e| e.to_string()))
        {
            Ok(n) => n,
            Err(e) => return refused(e),
        };
        let path = dir.join("mod.rs");
        if let Err(e) = io::write_file(&path, &index::render(kind, &names)) {
            return refused(e);
        }
        out.push(format!(
            "wrote {} ({} entries)",
            io::show(&path),
            names.len()
        ));
    }
    (0, out, vec![])
}

/// The whole program: arguments in, two writers out, exit code back.  An argument that is not
/// UTF-8 arrives as `None` and is a usage error (exit 2), and a failed write to standard output
/// is exit 2, never a panic.
pub fn main_with(args: &[Option<String>], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let text: Option<Vec<String>> = args.iter().cloned().collect();
    let Some(cmd) = text.as_deref().and_then(parse) else {
        let _ = writeln!(
            err,
            "usage: brick-proofs gen | check | index [--check] | conform [--brick <name>] [--versions-base <file> | --versions-base-git <ref>] [--require-versions-base] | conform --chip <bricks.lock>"
        );
        return 2;
    };
    let (code, lines, errors) = run(&cmd);
    for l in errors {
        let _ = writeln!(err, "{l}");
    }
    let wrote = lines
        .iter()
        .try_for_each(|l| writeln!(out, "{l}"))
        .and_then(|()| out.flush());
    if wrote.is_err() {
        let _ = writeln!(err, "cannot write to standard output");
        return 2;
    }
    code
}

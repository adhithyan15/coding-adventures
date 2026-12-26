//! The command line: parsing, `gen` and `check` (in a scratch program directory), `conform`,
//! `conform --chip`, `index`, and the exit codes (0 pass, 1 finding, 2 refusal).

mod common;
use brick_proofs::bricks;
use brick_proofs::cli::{current_rows, main_with, parse, run_with, Cmd};
use brick_proofs::conform::Ctx;
use brick_proofs::index::{render, Kind};
use common::*;
use std::path::PathBuf;

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn parsing() {
    assert_eq!(parse(&args(&["gen"])), Some(Cmd::Gen));
    assert_eq!(parse(&args(&["check"])), Some(Cmd::Check));
    assert_eq!(parse(&args(&["index"])), Some(Cmd::Index));
    assert_eq!(parse(&args(&["index", "--check"])), Some(Cmd::IndexCheck));
    assert_eq!(
        parse(&args(&["conform"])),
        Some(Cmd::Conform {
            brick: None,
            versions_base: None,
            versions_git: None,
            require_base: false
        })
    );
    assert_eq!(
        parse(&args(&[
            "conform",
            "--brick",
            "ripple-adder",
            "--versions-base",
            "b.lock"
        ])),
        Some(Cmd::Conform {
            brick: Some("ripple-adder".into()),
            versions_base: Some(PathBuf::from("b.lock")),
            versions_git: None,
            require_base: false
        })
    );
    assert_eq!(
        parse(&args(&[
            "conform",
            "--require-versions-base",
            "--versions-base-git",
            "origin/main"
        ])),
        Some(Cmd::Conform {
            brick: None,
            versions_base: None,
            versions_git: Some("origin/main".into()),
            require_base: true
        })
    );
    assert_eq!(
        parse(&args(&["conform", "--versions-base-git", "origin/main"])),
        Some(Cmd::Conform {
            brick: None,
            versions_base: None,
            versions_git: Some("origin/main".into()),
            require_base: false
        })
    );
    assert_eq!(
        parse(&args(&["conform", "--chip", "bricks.lock"])),
        Some(Cmd::ConformChip(PathBuf::from("bricks.lock")))
    );
    for bad in [
        vec![],
        vec!["nope"],
        vec!["gen", "x"],
        vec!["check", "--receipt", "x"],
        vec!["index", "--bad"],
        vec!["conform", "--brick"],
        vec!["conform", "--brick", "a", "--brick", "b"],
        vec!["conform", "--versions-base", "a", "--versions-base", "b"],
        vec!["conform", "--wrong", "a"],
        vec!["conform", "--chip"],
        vec!["conform", "--chip", "a", "b"],
        vec!["conform", "--versions-base-git"],
        vec![
            "conform",
            "--require-versions-base",
            "--require-versions-base",
        ],
        vec!["conform", "--require-versions-base", "x"],
        vec![
            "conform",
            "--versions-base-git",
            "a",
            "--versions-base",
            "b",
        ],
        vec![
            "conform",
            "--versions-base",
            "b",
            "--versions-base-git",
            "a",
        ],
        vec![
            "conform",
            "--versions-base-git",
            "a",
            "--versions-base-git",
            "b",
        ],
    ] {
        assert_eq!(parse(&args(&bad)), None, "{bad:?}");
    }
}

/// A scratch program directory and packages root (copies of the model index), so `gen` and `index`
/// never touch the real tree.
fn scratch() -> (Scratch, Ctx) {
    let dir = Scratch::new("cli");
    let mut ctx = Ctx::new(dir.path().join("prog"));
    ctx.packages_root = dir.path().join("pk");
    let models = ctx.packages_root.join("brick-models/src/models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::copy(
        packages_root().join("brick-models/Cargo.toml"),
        ctx.packages_root.join("brick-models/Cargo.toml"),
    )
    .unwrap();
    // the one path dependency of brick-models, as a manifest with no dependencies of its own
    // (a path dependency with no manifest is refused by the manifest scan)
    std::fs::create_dir_all(ctx.packages_root.join("hw-proof")).unwrap();
    std::fs::write(
        ctx.packages_root.join("hw-proof/Cargo.toml"),
        "[package]\nname = \"hw-proof\"\n",
    )
    .unwrap();
    // the model is the real file: conform binds the brick's model text to it byte for byte
    for m in [
        "cbus4",
        "clock_enable_div",
        "gpio",
        "input_sync",
        "mmio_decoder",
        "port_decoder",
        "port_latch",
        "read_reg",
        "reset_sync",
        "ripple_adder",
        "rom_image",
        // not a brick: the model of the rom-cut, which rom_image imports
        "rom_model",
        // not a brick: the shared model of the two decoders
        "table_decode",
        "timer",
        "vga_timing",
    ] {
        std::fs::copy(
            packages_root().join(format!("brick-models/src/models/{m}.rs")),
            models.join(format!("{m}.rs")),
        )
        .unwrap();
    }
    let names = [
        "cbus4",
        "clock_enable_div",
        "gpio",
        "input_sync",
        "mmio_decoder",
        "port_decoder",
        "port_latch",
        "read_reg",
        "reset_sync",
        "ripple_adder",
        "rom_image",
        "timer",
        "vga_timing",
    ]
    .map(String::from)
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    let mut with_cut = names.clone();
    with_cut.insert("rom_model".to_string());
    with_cut.insert("table_decode".to_string());
    std::fs::write(models.join("mod.rs"), render(Kind::Models, &with_cut)).unwrap();
    std::fs::create_dir_all(ctx.program_dir.join("src/bricks")).unwrap();
    for m in [
        "cbus4",
        "clock_enable_div",
        "gpio",
        "input_sync",
        "mmio_decoder",
        "port_decoder",
        "port_latch",
        "read_reg",
        "reset_sync",
        "ripple_adder",
        "rom_image",
        "timer",
        "vga_timing",
    ] {
        std::fs::copy(
            program_dir().join(format!("src/bricks/{m}.rs")),
            ctx.program_dir.join(format!("src/bricks/{m}.rs")),
        )
        .unwrap();
    }
    for f in ["lib.rs", "capabilities.rs"] {
        std::fs::copy(
            packages_root().join("brick-models/src").join(f),
            ctx.packages_root.join("brick-models/src").join(f),
        )
        .unwrap();
    }
    std::fs::write(
        ctx.program_dir.join("src/bricks/mod.rs"),
        render(Kind::Bricks, &names),
    )
    .unwrap();
    std::fs::create_dir_all(ctx.program_dir.join("contracts")).unwrap();
    for c in [
        "cbus4",
        "clock-enable-div",
        "gpio",
        "input-sync",
        "mmio-decoder",
        "port-decoder",
        "port-latch",
        "read-reg",
        "reset-sync",
        "ripple-adder",
        "rom-image",
        "timer",
        "vga-timing",
    ] {
        std::fs::copy(
            program_dir().join(format!("contracts/{c}.md")),
            ctx.program_dir.join(format!("contracts/{c}.md")),
        )
        .unwrap();
    }
    (dir, ctx)
}

#[test]
fn gen_then_check_then_every_way_check_fails() {
    let (_dir, ctx) = scratch();
    let b = bricks::all();
    // check before gen: no receipt, a refusal (2)
    assert_eq!(run_with(&Cmd::Check, &b, &ctx).0, 2);
    let (code, out, err) = run_with(&Cmd::Gen, &b, &ctx);
    assert_eq!((code, err.len()), (0, 0), "{err:?}");
    assert_eq!(out.len(), 14, "thirteen receipts and the versions table");
    let (code, out, _) = run_with(&Cmd::Check, &b, &ctx);
    assert_eq!(code, 0);
    assert!(out.iter().all(|l| l.ends_with("is current")));
    // the generated files equal the committed ones
    for f in [
        "receipts/cbus4.txt",
        "receipts/clock-enable-div.txt",
        "receipts/gpio.txt",
        "receipts/input-sync.txt",
        "receipts/mmio-decoder.txt",
        "receipts/port-decoder.txt",
        "receipts/port-latch.txt",
        "receipts/read-reg.txt",
        "receipts/reset-sync.txt",
        "receipts/ripple-adder.txt",
        "receipts/rom-image.txt",
        "receipts/timer.txt",
        "receipts/vga-timing.txt",
        "brick-versions.lock",
    ] {
        assert_eq!(
            std::fs::read_to_string(ctx.program_dir.join(f)).unwrap(),
            std::fs::read_to_string(program_dir().join(f)).unwrap(),
            "{f}"
        );
    }
    // a stale receipt is a finding (1)
    let r = ctx.receipt_path("ripple-adder");
    let t = std::fs::read_to_string(&r).unwrap();
    std::fs::write(&r, t.replacen("cases 512", "cases 511", 1)).unwrap();
    let (code, _, err) = run_with(&Cmd::Check, &b, &ctx);
    assert_eq!(code, 1);
    assert!(err[0].contains("ripple-adder"));
    std::fs::write(&r, t).unwrap();
    // a versions table that does not pin the module is a finding; garbage too; absent is a refusal
    let v = ctx.versions_path();
    let vt = std::fs::read_to_string(&v).unwrap();
    std::fs::write(&v, vt.replacen("hnlf-sha256:9", "hnlf-sha256:8", 1)).unwrap();
    let (code, _, err) = run_with(&Cmd::Check, &b, &ctx);
    assert_eq!(code, 1);
    assert!(err[0].contains("brick-versions.lock"));
    std::fs::write(&v, "junk\n").unwrap();
    assert_eq!(run_with(&Cmd::Check, &b, &ctx).0, 1);
    std::fs::remove_file(&v).unwrap();
    assert_eq!(run_with(&Cmd::Check, &b, &ctx).0, 2);
}

#[test]
fn gen_refuses_an_unwritable_target() {
    let (_dir, ctx) = scratch();
    // `receipts` is a file, so the receipt directory cannot be made
    std::fs::write(ctx.program_dir.join("receipts"), "x").unwrap();
    assert_eq!(run_with(&Cmd::Gen, &bricks::all(), &ctx).0, 2);
    // the versions table cannot be written: its path is a directory
    let (_dir, ctx) = scratch();
    std::fs::create_dir(ctx.versions_path()).unwrap();
    assert_eq!(run_with(&Cmd::Gen, &bricks::all(), &ctx).0, 2);
}

#[test]
fn conform_through_the_command_line() {
    let (_dir, ctx) = scratch();
    let b = bricks::all();
    assert_eq!(run_with(&Cmd::Gen, &b, &ctx).0, 0);
    let all = Cmd::Conform {
        brick: None,
        versions_base: None,
        versions_git: None,
        require_base: false,
    };
    let (code, out, _) = run_with(&all, &b, &ctx);
    assert_eq!(code, 0, "{out:?}");
    assert!(out
        .iter()
        .any(|l| l.contains("bump rule against the merge-base")));
    assert!(out.last().unwrap().ends_with("validated"));
    // one brick, with a merge-base table (the same table: no transition)
    let base = ctx.program_dir.join("base.lock");
    std::fs::copy(ctx.versions_path(), &base).unwrap();
    let one = Cmd::Conform {
        brick: Some("ripple-adder".into()),
        versions_base: Some(base.clone()),
        versions_git: None,
        require_base: false,
    };
    let (code, out, _) = run_with(&one, &b, &ctx);
    assert_eq!(code, 0, "{out:?}");
    assert!(!out.iter().any(|l| l.contains("pending: the bump rule")));
    assert!(out.iter().any(|l| l.contains("checked: the bump rule")));
    // an unknown brick, an unreadable or `..` base: refusals
    let nobody = Cmd::Conform {
        brick: Some("nobody".into()),
        versions_base: None,
        versions_git: None,
        require_base: false,
    };
    assert_eq!(run_with(&nobody, &b, &ctx).0, 2);
    let missing = Cmd::Conform {
        brick: None,
        versions_base: Some(ctx.program_dir.join("nope")),
        versions_git: None,
        require_base: false,
    };
    assert_eq!(run_with(&missing, &b, &ctx).0, 2);
    let dots = Cmd::Conform {
        brick: None,
        versions_base: Some(PathBuf::from("../x")),
        versions_git: None,
        require_base: false,
    };
    assert_eq!(run_with(&dots, &b, &ctx).0, 2);
    // a failure is exit 1 and is printed with its name
    std::fs::remove_file(ctx.contract_path("ripple-adder")).unwrap();
    let (code, out, _) = run_with(&all, &b, &ctx);
    assert_eq!(code, 1);
    assert!(
        out.iter().any(|l| l.contains("FAIL contract-missing")),
        "{out:?}"
    );
    assert!(out
        .iter()
        .any(|l| l == "conform: ripple-adder: NOT validated"));
    // a stale index is a failure of the precondition
    std::fs::write(ctx.program_dir.join("src/bricks/other.rs"), "").unwrap();
    let (code, out, _) = run_with(&all, &b, &ctx);
    assert_eq!(code, 1);
    assert!(out.iter().any(|l| l.contains("FAIL index-stale")));
}

#[test]
fn conform_chip_through_the_command_line() {
    let (_dir, ctx) = scratch();
    let b = bricks::all();
    assert_eq!(run_with(&Cmd::Gen, &b, &ctx).0, 0);
    // a lock citing the registered module: the command line resolves modules against the registry
    let receipt = std::fs::read_to_string(ctx.receipt_path("ripple-adder")).unwrap();
    let claim = receipt
        .lines()
        .find(|l| l.starts_with("brick-claim") && l.contains("width=4"))
        .unwrap();
    let w: Vec<&str> = claim.split(' ').collect();
    let (sha, claim_sha) = (w[6], w[w.len() - 1].trim_start_matches("sha256:"));
    let relies = "gate/brick/ripple-adder/width4/exhaustive,gate/brick/ripple-adder/width4/miter"
        .to_string();
    let lock = format!(
        "brick ripple-adder v1 params width=4 module ripple_adder_w4 module-sha {sha} claim-sha sha256:{claim_sha} relies {relies}\n"
    );
    let path = ctx.program_dir.join("bricks.lock");
    std::fs::write(&path, &lock).unwrap();
    let (code, out, _) = run_with(&Cmd::ConformChip(path.clone()), &b, &ctx);
    assert_eq!(code, 0, "{out:?}");
    assert!(out
        .iter()
        .any(|l| l.starts_with("brick-cite ripple-adder v1")));
    assert!(out.last().unwrap().ends_with("conforms"));
    // a stale claim-sha: exit 1, named
    std::fs::write(&path, lock.replace(claim_sha, &"ab".repeat(32))).unwrap();
    let (code, out, _) = run_with(&Cmd::ConformChip(path.clone()), &b, &ctx);
    assert_eq!(code, 1);
    assert!(
        out.iter().any(|l| l.contains("FAIL claim-not-current")),
        "{out:?}"
    );
    // unreadable, `..`, and not-a-lock
    assert_eq!(
        run_with(&Cmd::ConformChip(ctx.program_dir.join("nope")), &b, &ctx).0,
        2
    );
    assert_eq!(
        run_with(&Cmd::ConformChip(PathBuf::from("../bricks.lock")), &b, &ctx).0,
        2
    );
    std::fs::write(&path, "junk\n").unwrap();
    let (code, out, _) = run_with(&Cmd::ConformChip(path), &b, &ctx);
    assert_eq!(code, 1);
    assert!(out.iter().any(|l| l.contains("FAIL lock-malformed")));
}

#[test]
fn index_through_the_command_line() {
    let (_dir, ctx) = scratch();
    let b = bricks::all();
    assert_eq!(run_with(&Cmd::IndexCheck, &b, &ctx).0, 0);
    // a new brick file: the check fails, the rewrite fixes it
    std::fs::write(ctx.program_dir.join("src/bricks/zeta.rs"), "").unwrap();
    let (code, _, err) = run_with(&Cmd::IndexCheck, &b, &ctx);
    assert_eq!(code, 1);
    assert!(err[0].contains("index-stale"));
    let (code, out, _) = run_with(&Cmd::Index, &b, &ctx);
    assert_eq!(code, 0);
    assert!(out[0].contains("(14 entries)"));
    assert_eq!(run_with(&Cmd::IndexCheck, &b, &ctx).0, 0);
    // a stray file refuses the rewrite
    std::fs::write(ctx.program_dir.join("src/bricks/NOTES.txt"), "").unwrap();
    assert_eq!(run_with(&Cmd::Index, &b, &ctx).0, 2);
    // an unwritable index
    let (_dir, ctx) = scratch();
    std::fs::remove_file(ctx.program_dir.join("src/bricks/mod.rs")).unwrap();
    std::fs::create_dir(ctx.program_dir.join("src/bricks/mod.rs")).unwrap();
    assert_eq!(run_with(&Cmd::Index, &b, &ctx).0, 2);
    // the model directory missing
    let (_dir, mut ctx) = scratch();
    ctx.packages_root = ctx.packages_root.join("nowhere");
    assert_eq!(run_with(&Cmd::Index, &b, &ctx).0, 2);
}

#[test]
fn current_rows_are_the_registered_modules() {
    let rows = current_rows(&bricks::all()).unwrap();
    assert_eq!(rows.len(), 28);
    assert_eq!(rows.iter().filter(|r| r.name == "ripple-adder").count(), 2);
    assert_eq!(rows.iter().filter(|r| r.name == "vga-timing").count(), 4);
    // two bricks that share module names are refused
    let both: Vec<Box<dyn brick_proofs::kit::BrickProof>> = vec![
        Box::new(bricks::ripple_adder::Brick),
        Box::new(Dummy::good()),
    ];
    assert!(current_rows(&both).unwrap_err().contains("registration"));
}

#[test]
fn main_with_reports_and_never_panics() {
    let run = |a: &[Option<&str>]| {
        let a: Vec<Option<String>> = a.iter().map(|s| s.map(str::to_string)).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = main_with(&a, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    };
    let (code, _, err) = run(&[]);
    assert_eq!(code, 2);
    assert!(err.contains("usage:"));
    assert_eq!(run(&[None]).0, 2); // an argument that is not UTF-8
    assert_eq!(run(&[Some("bogus")]).0, 2);
    // the real tree (cwd is the program directory under `cargo test`)
    let (code, out, _) = run(&[Some("check")]);
    assert_eq!(code, 0, "{out}");
    let (code, out, _) = run(&[Some("index"), Some("--check")]);
    assert_eq!((code, out.trim()), (0, "the indexes are current"));
    // a refusal prints on standard error
    let (code, _, err) = run(&[Some("conform"), Some("--brick"), Some("nobody")]);
    assert_eq!(code, 2);
    assert!(err.contains("no brick named nobody"));
    // standard output that cannot be written is exit 2
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("closed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("closed"))
        }
    }
    let mut err = Vec::new();
    let a = vec![Some("index".to_string()), Some("--check".to_string())];
    assert_eq!(main_with(&a, &mut Broken, &mut err), 2);
    assert!(String::from_utf8(err).unwrap().contains("cannot write"));
}

// ------------------------------------------------- the bump rule from git (should-fix 6) --

fn git_in(dir: &std::path::Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "git {args:?}");
}

#[test]
fn the_bump_rule_runs_from_git_and_is_pending_when_git_cannot_say() {
    let (dir, ctx) = scratch();
    let b = bricks::all();
    assert_eq!(run_with(&Cmd::Gen, &b, &ctx).0, 0);
    let run = |r: &str| {
        run_with(
            &Cmd::Conform {
                brick: None,
                versions_base: None,
                versions_git: Some(r.to_string()),
                require_base: false,
            },
            &b,
            &ctx,
        )
    };
    // not a git checkout: pending, and the rest still passes
    let (code, out, _) = run("origin/main");
    assert_eq!(code, 0, "{out:?}");
    assert!(
        out.iter()
            .any(|l| l.contains("pending: the bump rule") && l.contains("not available")),
        "{out:?}"
    );
    // a checkout whose main has no table yet (the change that adds it): pending with that reason
    git_in(dir.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(dir.path().join("README"), "x").unwrap();
    git_in(dir.path(), &["add", "README"]);
    git_in(dir.path(), &["commit", "-q", "-m", "base"]);
    git_in(dir.path(), &["checkout", "-q", "-b", "feature"]);
    // on main itself (HEAD is the base) there is nothing to compare
    let (code, out, _) = run("main");
    assert_eq!(code, 0, "{out:?}");
    assert!(
        out.iter()
            .any(|l| l.contains("pending: the bump rule") && l.contains("base equals head")),
        "{out:?}"
    );
    std::fs::write(dir.path().join("work"), "x").unwrap();
    git_in(dir.path(), &["add", "work"]);
    git_in(dir.path(), &["commit", "-q", "-m", "work"]);
    let (code, out, _) = run("main");
    assert_eq!(code, 0, "{out:?}");
    assert!(
        out.iter().any(|l| l.contains("pending: the bump rule")
            && l.contains("does not exist at the merge base")),
        "{out:?}"
    );
    // main holds a table at a HIGHER version than this branch's: the rule is enforced
    git_in(dir.path(), &["checkout", "-q", "main"]);
    let lock = std::fs::read_to_string(ctx.versions_path()).unwrap();
    let rel = ctx.versions_path();
    let rel = rel.strip_prefix(dir.path()).unwrap().to_path_buf();
    std::fs::write(ctx.versions_path(), lock.replace(" v1 ", " v2 ")).unwrap();
    git_in(dir.path(), &["add", rel.to_str().unwrap()]);
    git_in(dir.path(), &["commit", "-q", "-m", "main has v2"]);
    git_in(dir.path(), &["checkout", "-q", "-b", "older", "main"]);
    std::fs::write(ctx.versions_path(), &lock).unwrap(); // this branch still pins v1
    git_in(dir.path(), &["add", rel.to_str().unwrap()]);
    git_in(dir.path(), &["commit", "-q", "-m", "older pins v1"]);
    let (code, out, _) = run("main");
    assert_eq!(code, 1, "{out:?}");
    assert!(
        out.iter().any(|l| l.contains("checked: the bump rule")),
        "{out:?}"
    );
    assert!(
        out.iter().any(|l| l.contains("FAIL lock-transition")),
        "{out:?}"
    );
    // a bad reference is a refusal
    assert_eq!(run("-x").0, 2);
}

#[test]
fn require_versions_base_turns_pending_into_a_finding() {
    let (dir, ctx) = scratch();
    let b = bricks::all();
    assert_eq!(run_with(&Cmd::Gen, &b, &ctx).0, 0);
    let with = |git_ref: Option<&str>, file: Option<&PathBuf>, require: bool| {
        run_with(
            &Cmd::Conform {
                brick: None,
                versions_base: file.cloned(),
                versions_git: git_ref.map(str::to_string),
                require_base: require,
            },
            &b,
            &ctx,
        )
    };
    // pending without the flag: exit 0, and said so
    let (code, out, _) = with(Some("origin/main"), None, false);
    assert_eq!(code, 0, "{out:?}");
    // with it: exit 1, with a name
    let (code, out, _) = with(Some("origin/main"), None, true);
    assert_eq!(code, 1, "{out:?}");
    assert!(
        out.iter().any(|l| l.contains("FAIL bump-rule-undecided")),
        "{out:?}"
    );
    // no base flag at all, with the requirement: also exit 1
    assert_eq!(with(None, None, true).0, 1);
    // a base that decides the rule satisfies it
    let base = dir.path().join("base.lock");
    std::fs::copy(ctx.versions_path(), &base).unwrap();
    let (code, out, _) = with(None, Some(&base), true);
    assert_eq!(code, 0, "{out:?}");
    assert!(out.iter().any(|l| l.contains("checked: the bump rule")));
}

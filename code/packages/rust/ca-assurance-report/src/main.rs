//! # Assurance Report CLI (VER01 / VER15 / VER-P028)
//!
//! Evaluates package weakness matrix, generates `assurance_report.json`,
//! and verifies assurance reports fail-closed.

#![deny(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::exit;

use coding_adventures_ca_assurance_report::lane_report::{
    lane_status, render_not_live, LaneStatus,
};
use coding_adventures_ca_assurance_report::{
    check_assumptions, generate_package_report, verify_assurance_report, verify_evidence,
    verify_profile, verify_rederivation, AssuranceReport, CheckVerdict, Evidence, ProfileKind,
    WeaknessRegistry,
};

/// `rust/<directory name>` and the `version = "..."` of the package's
/// `Cargo.toml`: the report names the package it was generated for, it does not
/// carry a hardcoded identity.
fn package_identity(dir: &std::path::Path) -> Result<(String, String), String> {
    let canon = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = canon
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("package directory has no name")?
        .to_string();
    // Same size cap as every other input; the version comes from the
    // `[package]` table only.
    let cargo = coding_adventures_ca_assurance_report::evidence::read_capped(
        &canon.join("Cargo.toml"),
        coding_adventures_ca_assurance_report::evidence::MAX_MANIFEST_BYTES,
    )
    .map_err(|e| format!("{}/Cargo.toml: {}", canon.display(), e.0))?;
    let cargo = String::from_utf8(cargo)
        .map_err(|_| format!("{}/Cargo.toml is not UTF-8", canon.display()))?;
    let version = coding_adventures_ca_assurance_report::evidence::package_version(&cargo)
        .map_err(|e| e.0)?;
    Ok((format!("rust/{name}"), version))
}

fn print_usage() {
    eprintln!("Usage: ca-assurance-report-rs [OPTIONS]");
    eprintln!();
    eprintln!("Options:");
    eprintln!("  --package-dir <DIR>    Package directory holding evidence/ (default: the report's directory, or .)");
    eprintln!("  --generate             Generate and emit assurance_report.json");
    eprintln!("  --profile <NAME>       Optional pin: the `name` the package's assurance-profile.json must declare.");
    eprintln!("  --profile-kind <K>     Optional pin: the `kind` (transform | decompressor) the profile file must declare;");
    eprintln!("                         a BUILD line pins it so the file's author cannot flip it and regenerate");
    eprintln!("                         The profile itself is data: <package-dir>/assurance-profile.json (VER04h section 9");
    eprintln!("                         item 22), hash-bound into the report as profile_sha256; there is no built-in profile");
    eprintln!("  --check <FILE>         Verify an existing assurance_report.json fail-closed");
    eprintln!("  --allow-unverified     Accept `unverified::` evidence ids (static attestations no tool checks);");
    eprintln!("                         without it --check fails on any such id");
    eprintln!("                         (temporary; tracked by backlog item WD-008; every accepted id is printed)");
    eprintln!("  --strict               Fail on VER13 rule AC-10 (a catalogue entry naming the package that");
    eprintln!("                         no claim uses) instead of printing a warning");
    eprintln!();
    eprintln!(
        "The VER13 assumption catalogue (code/assumptions/) is found above the package directory;"
    );
    eprintln!("--check fails closed when the report's catalogue pin differs from it (AC-14).");
    eprintln!("  --check-lane <PKG>     Load one non-Rust lane (<lane>/<name>, e.g. python/ct-compare) with the lane loader");
    eprintln!("                         and print its readiness (VER04i section 8.3). An active lane that fails to load");
    eprintln!("                         exits 1. A lane the registry lacks (ABSENT) or only plans (PLANNED) is reported and");
    eprintln!("                         exits 0, unless --require-active is given");
    eprintln!("  --require-active       With --check-lane: exit 1 unless the lane is active and every readiness check passed");
    eprintln!("  --repo-root <DIR>      With --check-lane: the repository root (default: .). With --check-hw-claims: the one");
    eprintln!("                         trust root, REQUIRED, a strict ancestor of --package-dir");
    eprintln!("  --check-hw-claims <FILE>  Check a hardware claim manifest (VER18 section 8.8, e.g. an ingot4-proofs");
    eprintln!("                         evidence/hw-claims.json) against the signed catalogue and the unsigned id proposal");
    eprintln!("                         of --repo-root and the pinned receipt files of --package-dir, and print the rows;");
    eprintln!("                         exit 1 on any refusal. Requires --repo-root, --package-dir and --receipts. It re-runs");
    eprintln!("                         no proof: run the chip client's `check` and `check-cpu` first, in the same run");
    eprintln!("  --receipts <F,F,...>   With --check-hw-claims: the receipt files, relative to --package-dir, that were just");
    eprintln!("                         re-verified (e.g. receipts/blocks.txt,receipts/cpu.txt). The manifest must list");
    eprintln!("                         exactly these, in this order; it does not choose its own receipts");
    eprintln!("  --registry <FILE>      Path to weakness-registry-v1.json");
    eprintln!("  --commit <SHA>         Commit SHA to record in generated report");
    eprintln!("  --help                 Display this help message");
}

/// Read the report with the same size cap as the manifests.
fn read_report(path: &std::path::Path) -> Result<String, String> {
    let bytes = coding_adventures_ca_assurance_report::evidence::read_capped(
        path,
        coding_adventures_ca_assurance_report::evidence::MAX_MANIFEST_BYTES,
    )
    .map_err(|e| e.0)?;
    String::from_utf8(bytes).map_err(|_| "report is not UTF-8".to_string())
}

fn write_stderr_line(msg: &str) {
    use std::io::Write;
    let _ = std::io::stderr().write_all(msg.as_bytes());
    let _ = std::io::stderr().write_all(b"\n");
}

fn find_default_registry() -> WeaknessRegistry {
    // Try local relative path to specs
    let candidates = [
        PathBuf::from("code/specs/data/weakness-registry-v1.json"),
        PathBuf::from("../../../specs/data/weakness-registry-v1.json"),
        PathBuf::from("../../../../specs/data/weakness-registry-v1.json"),
        PathBuf::from("../../specs/data/weakness-registry-v1.json"),
    ];

    for path in &candidates {
        if path.is_file() {
            if let Ok(reg) = WeaknessRegistry::load_from_file(path) {
                return reg;
            }
        }
    }

    // Fall back to embedded snapshot
    WeaknessRegistry::embedded()
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut package_dir: Option<PathBuf> = None;
    let mut check_file: Option<PathBuf> = None;
    let mut generate = false;
    let mut allow_unverified = false;
    let mut strict = false;
    let mut registry_file: Option<PathBuf> = None;
    let mut commit_sha = "HEAD".to_string();
    let mut check_lane: Option<String> = None;
    let mut require_active = false;
    let mut check_hw: Option<PathBuf> = None;
    let mut repo_root: Option<PathBuf> = None;
    // The pinned receipt set of --check-hw-claims, as given (comma-separated).
    let mut hw_receipts: Option<String> = None;
    // Set only by an explicit `--profile`: the profile file's name must equal it.
    let mut profile_requested: Option<String> = None;
    let mut profile_kind_requested: Option<ProfileKind> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--package-dir" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --package-dir requires an argument");
                    exit(2);
                }
                package_dir = Some(PathBuf::from(&args[i]));
            }
            "--check" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --check requires an argument");
                    exit(2);
                }
                check_file = Some(PathBuf::from(&args[i]));
            }
            "--generate" => {
                generate = true;
            }
            "--allow-unverified" => {
                allow_unverified = true;
            }
            "--check-lane" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --check-lane requires an argument");
                    exit(2);
                }
                check_lane = Some(args[i].clone());
            }
            "--require-active" => {
                require_active = true;
            }
            "--check-hw-claims" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --check-hw-claims requires an argument");
                    exit(2);
                }
                check_hw = Some(PathBuf::from(&args[i]));
            }
            "--repo-root" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --repo-root requires an argument");
                    exit(2);
                }
                repo_root = Some(PathBuf::from(&args[i]));
            }
            "--receipts" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --receipts requires an argument");
                    exit(2);
                }
                hw_receipts = Some(args[i].clone());
            }
            "--strict" => {
                strict = true;
            }
            "--profile" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --profile requires an argument");
                    exit(2);
                }
                profile_requested = Some(args[i].clone());
            }
            "--profile-kind" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --profile-kind requires an argument");
                    exit(2);
                }
                profile_kind_requested = match args[i].parse() {
                    Ok(k) => Some(k),
                    Err(e) => {
                        eprintln!("Error: {e}");
                        exit(2);
                    }
                };
            }
            "--registry" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --registry requires an argument");
                    exit(2);
                }
                registry_file = Some(PathBuf::from(&args[i]));
            }
            "--commit" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: --commit requires an argument");
                    exit(2);
                }
                commit_sha = args[i].clone();
            }
            "--help" | "-h" => {
                print_usage();
                exit(0);
            }
            other => {
                eprintln!("Error: unknown option '{other}'");
                print_usage();
                exit(2);
            }
        }
        i += 1;
    }

    // Hardware claim manifest (VER18 8.8): its own mode, like the lane check.
    if let Some(manifest) = check_hw {
        if check_file.is_some() || generate || check_lane.is_some() {
            eprintln!("Error: --check-hw-claims cannot be combined with --check, --generate or --check-lane");
            exit(2);
        }
        if require_active {
            eprintln!("Error: --require-active is only meaningful with --check-lane");
            exit(2);
        }
        // Nothing is discovered and nothing defaults (VER18 14.6): the caller names the trust
        // root, the package and the receipt files it has itself re-verified.
        //
        //   --repo-root     where the signed catalogue and the unsigned proposal are read; a
        //                   default of `.` or "the nearest catalogue above the working
        //                   directory" would let a package that ships its own code/assumptions
        //                   be its own trust root when the reader is run from inside it
        //   --package-dir   where the receipt names resolve; a strict descendant of the root
        //   --receipts      the pinned receipt set; the manifest must list exactly these, so it
        //                   cannot point at a file no proof run regenerates or leave one out
        let (Some(root), Some(package), Some(receipts)) = (&repo_root, &package_dir, &hw_receipts)
        else {
            eprintln!("Error: --check-hw-claims requires --repo-root <DIR>, --package-dir <DIR> and --receipts <FILE,FILE,...>");
            eprintln!("       (the trust root, the package the receipts are in, and the receipt files that were just re-verified;");
            eprintln!("       none of them is discovered or taken from the manifest)");
            exit(2);
        };
        let receipts: Vec<&str> = receipts.split(',').collect();
        let result = coding_adventures_ca_assurance_report::hardware::check_hw_claims_at(
            root, package, &manifest, &receipts,
        );
        match result {
            Ok(report) => {
                print!("{}", report.render());
                exit(0);
            }
            Err(e) => {
                eprintln!("HARDWARE CLAIMS CHECK FAILED: {e}");
                exit(1);
            }
        }
    }

    // Lane check (VER04i 8.3): a different mode from --check and --generate, which are
    // about one Rust package's report; refuse a mix rather than guess which was meant.
    if hw_receipts.is_some() {
        eprintln!("Error: --receipts is only meaningful with --check-hw-claims");
        exit(2);
    }
    if check_lane.is_none() && (require_active || repo_root.is_some()) {
        eprintln!("Error: --require-active and --repo-root are only meaningful with --check-lane");
        exit(2);
    }
    if let Some(package) = check_lane {
        if check_file.is_some() || generate {
            eprintln!("Error: --check-lane cannot be combined with --check or --generate");
            exit(2);
        }
        let root = repo_root.unwrap_or_else(|| PathBuf::from("."));
        // Say which tree was checked: a wrong --repo-root must be visible.
        let shown_root = std::path::absolute(&root)
            .unwrap_or_else(|_| root.clone())
            .display()
            .to_string();
        match lane_status(&root, &package) {
            Ok(LaneStatus::Live(loaded)) => {
                println!("repo root: {shown_root}");
                println!("rung: LIVE");
                print!("{}", loaded.render_readiness());
                exit(0);
            }
            Ok(status) => {
                println!("repo root: {shown_root}");
                print!("{}", render_not_live(&package, &status));
                if require_active {
                    eprintln!(
                        "LANE CHECK FAILED: {package} is not an active lane (--require-active)"
                    );
                    exit(1);
                }
                exit(0);
            }
            Err(e) => {
                eprintln!("LANE CHECK FAILED: {e}");
                exit(1);
            }
        }
    }

    let registry = if let Some(path) = registry_file {
        match WeaknessRegistry::load_from_file(&path) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Error loading registry from {}: {e}", path.display());
                exit(2);
            }
        }
    } else {
        find_default_registry()
    };

    if let Some(file_path) = check_file {
        let content = match read_report(&file_path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Error reading report file {}: {e}", file_path.display());
                exit(2);
            }
        };

        let report = match AssuranceReport::from_json_str(&content) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Error parsing report JSON: {e}");
                exit(1);
            }
        };

        // Cross-check the report against the evidence manifests (VER04h §9).
        // The package directory is the report's own directory unless given.
        let dir = package_dir
            .clone()
            .unwrap_or_else(|| match file_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            });
        let evidence = match Evidence::load(&dir) {
            Ok(ev) => ev,
            Err(e) => {
                write_stderr_line(&format!("ASSURANCE VERIFICATION FAILED: {e}"));
                exit(1);
            }
        };
        if let Err(e) = verify_profile(&report, profile_requested.as_deref()) {
            eprintln!("ASSURANCE VERIFICATION FAILED: {e}");
            exit(1);
        }
        // The pin is also held to the file itself (name and kind): BUILD may only assert which
        // profile it means, and what kind of package it is.
        if let Err(e) = evidence
            .profile
            .verify_pin(profile_requested.as_deref(), profile_kind_requested)
        {
            eprintln!("ASSURANCE VERIFICATION FAILED: {e}");
            exit(1);
        }
        match verify_evidence(&report, &evidence) {
            Ok(unverified) => {
                if !unverified.is_empty() {
                    // The honest default is to refuse: an `unverified::` id is a
                    // sentence somebody wrote, not evidence any tool produced.
                    if !allow_unverified {
                        eprintln!(
                            "ASSURANCE VERIFICATION FAILED: {} evidence id(s) are static attestations no tool checks \
                             (pass --allow-unverified to accept them): {}",
                            unverified.len(),
                            unverified.join(", ")
                        );
                        exit(1);
                    }
                    // Name every accepted id: a bare count hides which sentences
                    // were taken on trust.  The flag is temporary (backlog WD-008).
                    println!(
                        "note: {} evidence id(s) are static attestations no tool checks \
                         (accepted by --allow-unverified, a temporary flag tracked by backlog item WD-008):",
                        unverified.len()
                    );
                    for id in &unverified {
                        println!("  accepted unverified: {id}");
                    }
                }
            }
            Err(e) => {
                write_stderr_line(&format!("ASSURANCE VERIFICATION FAILED: {e}"));
                exit(1);
            }
        }

        // VER13 AC-10: entries naming this package that nothing in the report
        // uses are flagged for removal (VER00 section 7.5.2): a warning by
        // default, an error under --strict.  (verify_evidence already ran
        // every other assumption rule.)
        // AR-001: the matrix (and so every reason sentence, including the ones the profile
        // supplies) is re-derived from the evidence and the bound profile.
        if let Err(e) = verify_rederivation(&report, &evidence, &registry) {
            eprintln!("ASSURANCE VERIFICATION FAILED: {e}");
            exit(1);
        }

        match check_assumptions(&report, &evidence, strict) {
            Ok(summary) => {
                for id in &summary.unused {
                    println!(
                        "warning: AC-10 UnusedAssumption: {id} names {} but matches no claim",
                        report.package
                    );
                }
            }
            Err(e) => {
                write_stderr_line(&format!("ASSURANCE VERIFICATION FAILED: {e}"));
                exit(1);
            }
        }

        match verify_assurance_report(&report, &registry) {
            Ok(verdict) => {
                match verdict {
                    CheckVerdict::Pass => {
                        println!("ASSURANCE VERDICT: PASS [Package {}]", report.package);
                    }
                    CheckVerdict::ReportOnly(reason) => {
                        println!(
                            "ASSURANCE VERDICT: REPORT-ONLY [Package {}] ({})",
                            report.package, reason
                        );
                    }
                }
                exit(0);
            }
            Err(e) => {
                write_stderr_line(&format!("ASSURANCE VERIFICATION FAILED: {e}"));
                exit(1);
            }
        }
    }

    if generate {
        let package_dir = package_dir.unwrap_or_else(|| PathBuf::from("."));
        let target_file = package_dir.join("assurance_report.json");
        let evidence = match Evidence::load(&package_dir) {
            Ok(ev) => ev,
            Err(e) => {
                eprintln!("Error: {e}");
                exit(1);
            }
        };
        if let Err(e) = evidence
            .profile
            .verify_pin(profile_requested.as_deref(), profile_kind_requested)
        {
            eprintln!("Error: {e}");
            exit(2);
        }
        let (package_id, version) = match package_identity(&package_dir) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Error: {e}");
                exit(1);
            }
        };
        let report =
            match generate_package_report(&package_id, &version, &commit_sha, &registry, &evidence)
            {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Error generating report: {e}");
                    exit(1);
                }
            };

        // Self-check before writing: shape, then evidence cross-check.
        if let Err(e) = verify_assurance_report(&report, &registry) {
            eprintln!("Generated report failed internal verification: {e}");
            exit(1);
        }
        if let Err(e) = verify_evidence(&report, &evidence) {
            write_stderr_line(&format!(
                "Generated report failed evidence verification: {e}"
            ));
            exit(1);
        }
        if let Err(e) = verify_rederivation(&report, &evidence, &registry) {
            eprintln!("Generated report failed re-derivation: {e}");
            exit(1);
        }

        let json_str = match report.to_json_string_bounded() {
            Ok(json) => json,
            Err(e) => {
                eprintln!("Generated report exceeds the --check reader limit: {e}");
                exit(1);
            }
        };
        if let Err(e) = fs::write(&target_file, format!("{json_str}\n")) {
            eprintln!("Error writing {}: {e}", target_file.display());
            exit(2);
        }

        println!("Generated assurance report at {}", target_file.display());
        println!("Verdict: {}", report.verdict);
        exit(0);
    }

    print_usage();
    exit(2);
}

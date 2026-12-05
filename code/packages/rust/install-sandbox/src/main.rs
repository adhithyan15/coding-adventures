//! `install-sandbox` command line. See SC01.
//!
//! ```text
//! install-sandbox run --dir DIR [--manifest FILE] [--pass-env NAME]...
//!                     [--tool-dir DIR]... [--timeout-secs N]
//!                     [--report FILE] [--package NAME] -- PROGRAM [ARGS...]
//! ```
//!
//! Exit codes: 0 pass, 1 child failed, 2 usage, 3 sandbox unavailable,
//! 10 violation, 11 timeout, 12 detection incomplete.

use install_sandbox::policy::Allowlist;
use install_sandbox::runner::{self, RunConfig, RunError};
use std::path::PathBuf;
use std::time::Duration;

const DEFAULT_TIMEOUT_SECS: u64 = 120;

fn usage(message: &str) -> i32 {
    eprintln!("install-sandbox: {message}");
    eprintln!(
        "usage: install-sandbox run --dir DIR [--manifest FILE] [--pass-env NAME]... \
         [--tool-dir DIR]... [--timeout-secs N] [--report FILE] [--package NAME] -- PROGRAM [ARGS...]"
    );
    2
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("run") {
        return usage("expected the `run` subcommand");
    }
    let mut dir: Option<PathBuf> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut report_path: Option<PathBuf> = None;
    let mut package: Option<String> = None;
    let mut pass_env = Vec::new();
    let mut tool_dirs = Vec::new();
    let mut timeout = DEFAULT_TIMEOUT_SECS;
    let mut command = Vec::new();

    let mut i = 1;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--" {
            command = args[i + 1..].to_vec();
            break;
        }
        let Some(value) = args.get(i + 1) else {
            return usage(&format!("{flag} needs a value"));
        };
        match flag {
            "--dir" => dir = Some(PathBuf::from(value)),
            "--manifest" => manifest = Some(PathBuf::from(value)),
            "--report" => report_path = Some(PathBuf::from(value)),
            "--package" => package = Some(value.clone()),
            "--pass-env" => pass_env.push(value.clone()),
            "--tool-dir" => tool_dirs.push(value.clone()),
            "--timeout-secs" => match value.parse::<u64>() {
                Ok(n) if n > 0 => timeout = n,
                _ => return usage("--timeout-secs must be a positive integer"),
            },
            other => return usage(&format!("unknown flag {other}")),
        }
        i += 2;
    }
    let Some(dir) = dir else {
        return usage("--dir is required");
    };

    let mut allow = match &manifest {
        Some(path) => match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| Allowlist::from_manifest_json(&text).map_err(|e| e.to_string()))
        {
            Ok(a) => a,
            Err(e) => return usage(&format!("allowlist: {e}")),
        },
        None => Allowlist::empty(),
    };
    for d in &tool_dirs {
        if let Err(e) = allow.allow_tool_dir(d) {
            return usage(&e.to_string());
        }
    }
    for n in &pass_env {
        if let Err(e) = allow.allow_env(n) {
            return usage(&e.to_string());
        }
    }

    let config = RunConfig {
        package: package.unwrap_or_else(|| {
            dir.file_name().map_or_else(
                || "package".to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        }),
        dir,
        allow,
        command,
        timeout: Duration::from_secs(timeout),
    };
    match runner::run(&config) {
        Ok(report) => {
            let json = report.to_json().pretty();
            if let Some(path) = report_path {
                if let Err(e) = std::fs::write(&path, &json) {
                    eprintln!("install-sandbox: cannot write report: {e}");
                    return 2;
                }
            }
            print!("{json}");
            report.overall().exit_code()
        }
        Err(RunError::Unavailable(m)) => {
            eprintln!("install-sandbox: sandbox unavailable, refusing to run: {m}");
            3
        }
        Err(e @ (RunError::Usage(_) | RunError::Policy(_) | RunError::Profile(_))) => {
            usage(&e.to_string())
        }
        Err(e) => {
            eprintln!("install-sandbox: {e}");
            2
        }
    }
}

fn main() {
    std::process::exit(real_main());
}

//! The `pif-check` command line, as a function so tests can call it in-process.
//!
//! ```text
//!   pif-check --store <dir> --chain <file> (--allow <file> | --signoff <file> | --unsafe-no-allow)
//!             [--allow-no-claim] [--withdrawn-logic <n,n,...>] [--goals <file>] [--registry <file>]
//!   pif-check --control-binding-diagnostic --profile <adl|plain> --store <dir> --chain <file>
//!             --signoff <file> --rules <file> --goals <file> [--dependency-closure <claim-id>]
//! ```
//!
//! * exit 0: the ordinary chain check passed, or the strict diagnostic comparisons passed;
//!   the JSON report (one line) is on standard output. Diagnostic success is not a certificate
//!   or an authorization decision;
//! * exit 1: the gate refused; a JSON line `{"ok":false,"error":<code>,"detail":...}` is on
//!   standard output, so a machine reads the same channel either way;
//! * exit 2: a usage error; a message is on standard error;
//! * exit 3: the base chain is **unvetted**: neither an allow-list nor a sign-off was given and
//!   `--unsafe-no-allow` was not. The gate fails closed: a base chain that nobody vetted is
//!   not an environment to check a proof in.
//!
//! The report's top-level `"base_trust"` says how the base was vetted: `"signoff-checked"` (the
//! sign-off comparisons passed, without detached-signature authentication), `"allow-listed"
//! (every base file is on the allow-list) or `"unvetted"` (only with `--unsafe-no-allow`).
//!
//! Nothing is written anywhere and nothing is fetched from a network: the only inputs are the
//! files named on the command line and the store directory.

use crate::chain::{load_chain, LoadOptions};
use crate::claims::claim_reports;
use crate::control::{
    check_shape, claim_id_ok, effective_chain, parse_allow, parse_chain, parse_signoff,
    parse_signoff_control_binding, ControlProfile, Role,
};
use crate::dependency_closure::{checked_goal_closure, summarize_closure, ClosureBudget};
use crate::digest::Digest;
use crate::error::CheckError;
use crate::goals::{aggregate, check_goals, list_constants, parse_goals_list};
use crate::registry::Registry;
use crate::report::{
    control_binding_diagnostic_with_closure, error_report, success_report,
    ControlBindingDiagnostic, Provided,
};
use crate::resolver::{DirSource, Resolver};
use std::fs;
use std::io::Read;
use std::path::Path;

/// What running the tool produced.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// The size cap on a control file (chain, sign-off, allow-list).
pub const MAX_CONTROL_BYTES: u64 = 16 << 20;

const USAGE: &str = "usage: pif-check --store <dir> --chain <file> (--allow <file> | --signoff <file> | --unsafe-no-allow) [--allow-no-claim] [--withdrawn-logic <n,n,...>] [--goals <file>] [--registry <file>] [--control-binding-diagnostic --profile <adl|plain> --signoff <file> --rules <file> --goals <file> [--dependency-closure <claim-id>]]\n";

/// The parsed command line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub store: String,
    pub chain: String,
    pub signoff: Option<String>,
    /// The raw rules control file, accepted only by the strict diagnostic mode.
    pub rules: Option<String>,
    /// The caller-selected profile, independent of the profile recorded in the sign-off.
    pub profile: Option<ControlProfile>,
    /// Emit the non-authoritative raw control-binding diagnostic.
    pub control_binding_diagnostic: bool,
    /// Include the bounded closure of exactly one checked final-Claim theorem.
    pub dependency_closure: Option<String>,
    pub allow: Option<String>,
    /// The goals list (one line per claim: claim id, display CTE).
    pub goals: Option<String>,
    /// The axiom registry file.
    pub registry: Option<String>,
    /// Check a base chain that nobody vetted (reported as `"base_trust":"unvetted"`).
    pub unsafe_no_allow: bool,
    /// Accept a chain with no claim file.
    pub allow_no_claim: bool,
    /// Gate configuration: `logic` versions the pin file has withdrawn.
    pub withdrawn_logic: Vec<u32>,
}

/// Parse the command line. Unknown flags, repeats and missing values are usage errors.
pub fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let (mut store, mut chain, mut withdrawn, mut profile) =
        (None, None, None::<String>, None::<String>);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--unsafe-no-allow" | "--allow-no-claim" | "--control-binding-diagnostic" => {
                let slot = if flag == "--unsafe-no-allow" {
                    &mut a.unsafe_no_allow
                } else if flag == "--allow-no-claim" {
                    &mut a.allow_no_claim
                } else {
                    &mut a.control_binding_diagnostic
                };
                if std::mem::replace(slot, true) {
                    return Err(format!("{flag} given twice"));
                }
                continue;
            }
            _ => {}
        }
        let v = it
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))?
            .clone();
        let slot = match flag.as_str() {
            "--store" => &mut store,
            "--chain" => &mut chain,
            "--signoff" => &mut a.signoff,
            "--rules" => &mut a.rules,
            "--allow" => &mut a.allow,
            "--goals" => &mut a.goals,
            "--registry" => &mut a.registry,
            "--withdrawn-logic" => &mut withdrawn,
            "--profile" => &mut profile,
            "--dependency-closure" => &mut a.dependency_closure,
            _ => return Err(format!("unknown argument {flag}")),
        };
        if slot.replace(v).is_some() {
            return Err(format!("{flag} given twice"));
        }
    }
    a.store = store.ok_or("--store is required")?;
    a.chain = chain.ok_or("--chain is required")?;
    if let Some(w) = withdrawn {
        a.withdrawn_logic = w
            .split(',')
            .map(|x| {
                x.parse::<u32>()
                    .map_err(|_| format!("bad --withdrawn-logic entry {x:?}"))
            })
            .collect::<Result<_, _>>()?;
    }
    if let Some(p) = profile {
        a.profile = Some(
            ControlProfile::parse(&p)
                .ok_or_else(|| "--profile must be exactly adl or plain".to_string())?,
        );
    }
    if a.dependency_closure
        .as_deref()
        .is_some_and(|claim_id| !claim_id_ok(claim_id))
    {
        return Err("--dependency-closure needs a valid claim id".to_string());
    }
    if a.control_binding_diagnostic {
        if a.signoff.is_none() || a.rules.is_none() || a.profile.is_none() || a.goals.is_none() {
            return Err(
                "--control-binding-diagnostic requires --signoff, --rules, --profile and --goals"
                    .to_string(),
            );
        }
        if a.allow.is_some() || a.unsafe_no_allow || a.allow_no_claim {
            return Err(
                "--control-binding-diagnostic cannot be combined with allow or claim bypass flags"
                    .to_string(),
            );
        }
        if a.registry.is_some() || !a.withdrawn_logic.is_empty() {
            return Err(
                "--control-binding-diagnostic does not bind --registry or --withdrawn-logic"
                    .to_string(),
            );
        }
    } else if a.rules.is_some() || a.profile.is_some() || a.dependency_closure.is_some() {
        return Err(
            "--rules, --profile and --dependency-closure require --control-binding-diagnostic"
                .to_string(),
        );
    }
    Ok(a)
}

/// Read a control file as UTF-8 text. It must be a regular file (not a symbolic link, a FIFO or
/// a device: opening a FIFO would block forever) and at most [`MAX_CONTROL_BYTES`].
pub fn read_text(what: &'static str, path: &str) -> Result<String, CheckError> {
    let bad = |why| CheckError::BadControlFile { what, line: 0, why };
    // Look before opening: `symlink_metadata` does not follow a link and never blocks.
    let meta = fs::symlink_metadata(Path::new(path)).map_err(|_| bad("cannot be opened"))?;
    if !meta.is_file() {
        return Err(bad("is not a regular file"));
    }
    let f = fs::File::open(Path::new(path)).map_err(|_| bad("cannot be opened"))?;
    // And again on the open handle (fstat), so a swap between the two calls is caught.
    if !f.metadata().map_err(|_| bad("cannot be read"))?.is_file() {
        return Err(bad("is not a regular file"));
    }
    let mut bytes = Vec::new();
    f.take(MAX_CONTROL_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| bad("cannot be read"))?;
    if bytes.len() as u64 > MAX_CONTROL_BYTES {
        return Err(bad("too large"));
    }
    String::from_utf8(bytes).map_err(|_| bad("is not UTF-8"))
}

/// How the base chain was vetted.
fn base_trust(a: &Args) -> Result<&'static str, CheckError> {
    if a.signoff.is_some() {
        // This CLI checks the sign-off's bindings but does not authenticate a
        // detached signature. Reserve "signed" for a future authenticated gate.
        Ok("signoff-checked")
    } else if a.allow.is_some() {
        Ok("allow-listed")
    } else if a.unsafe_no_allow {
        Ok("unvetted")
    } else {
        Err(CheckError::Unvetted)
    }
}

fn check(a: &Args) -> Result<String, CheckError> {
    if a.control_binding_diagnostic {
        return check_control_binding_diagnostic(a);
    }
    // Fail closed before touching any file: no vetting, no check.
    let trust = base_trust(a)?;
    let chain = parse_chain(&read_text("chain", &a.chain)?)?;
    let signoff = match a.signoff.as_deref() {
        Some(p) => Some(parse_signoff(&read_text("sign-off", p)?)?),
        None => None,
    };
    let allow = match a.allow.as_deref() {
        Some(p) => Some(parse_allow(&read_text("allow-list", p)?)?),
        None => None,
    };
    let list = match a.goals.as_deref() {
        Some(p) => Some(parse_goals_list(&read_text("goals list", p)?)?),
        None => None,
    };
    let registry = match a.registry.as_deref() {
        Some(p) => Some(Registry::parse(&read_text("registry", p)?)?),
        None => None,
    };
    let chain = effective_chain(chain, signoff.as_ref())?;
    check_shape(&chain)?;
    if !a.allow_no_claim && !chain.iter().any(|e| e.role == Role::Claim) {
        return Err(CheckError::NoClaimFile);
    }
    let source = DirSource::new(&a.store);
    let resolver = Resolver::new(&source);
    let opts = LoadOptions {
        allow: allow.as_ref(),
        withdrawn_logic: a.withdrawn_logic.clone(),
        goal_constants: list.as_deref().map(list_constants).unwrap_or_default(),
        registry: registry.as_ref(),
        max_unsigned_chain_bytes: None,
    };
    let loaded = load_chain(&resolver, &chain, &opts)?;
    if let Some(expected) = signoff.as_ref().and_then(|s| s.base_environment) {
        let actual: Digest = loaded.base_environment;
        if expected != actual {
            return Err(CheckError::SignoffBaseEnvironmentMismatch {
                expected: expected.hex(),
                actual: actual.hex(),
            });
        }
    }
    let goals = check_goals(&loaded, list.as_deref(), signoff.as_ref())?;
    let agg = aggregate(&goals, &loaded.base_environment);
    let claims = claim_reports(&loaded, &goals, registry.as_ref())?;
    let provided = Provided {
        registry: registry.is_some(),
        allow_list: allow.is_some(),
        goals_list: list.is_some(),
        signoff: signoff.is_some(),
        base_trust: trust,
    };
    Ok(success_report(&loaded, &provided, &claims, &agg).render())
}

/// Run the opt-in raw control-binding diagnostic through the same loader and goal checker.
///
/// The full caller chain is mandatory: unlike the legacy interface, this mode never lets
/// `effective_chain` fill a missing base from the sign-off and then compare that vector to itself.
fn check_control_binding_diagnostic(a: &Args) -> Result<String, CheckError> {
    base_trust(a)?;
    let chain_text = read_text("chain", &a.chain)?;
    let signoff_text = read_text("sign-off", a.signoff.as_deref().unwrap_or_default())?;
    let rules_text = read_text("rules", a.rules.as_deref().unwrap_or_default())?;
    let goals_text = read_text("goals list", a.goals.as_deref().unwrap_or_default())?;
    let raw_control_digests = [
        Digest::of(chain_text.as_bytes()),
        Digest::of(signoff_text.as_bytes()),
        Digest::of(rules_text.as_bytes()),
        Digest::of(goals_text.as_bytes()),
    ];

    if !rules_text.as_bytes().starts_with(b"pif-rules 2\n") {
        return Err(CheckError::BadControlFile {
            what: "rules",
            line: 1,
            why: "expected exact pif-rules 2 header",
        });
    }
    let control_signoff = parse_signoff_control_binding(&signoff_text)?;
    let signoff = control_signoff.signoff;
    let expected_rules = control_signoff.rules_sha256;
    let actual_rules = raw_control_digests[2];
    if expected_rules != actual_rules {
        return Err(CheckError::BadControlFile {
            what: "rules",
            line: 0,
            why: "raw-byte digest differs from sign-off",
        });
    }
    let profile = a.profile.ok_or(CheckError::BadControlFile {
        what: "profile",
        line: 0,
        why: "missing caller-selected profile",
    })?;
    if control_signoff.profile != profile {
        return Err(CheckError::BadControlFile {
            what: "sign-off",
            line: 0,
            why: "caller-selected profile differs from sign-off",
        });
    }

    let caller_chain = parse_chain(&chain_text)?;
    check_shape(&caller_chain)?;
    if caller_chain
        .last()
        .is_none_or(|entry| entry.role != Role::Claim)
    {
        return Err(CheckError::NoClaimFile);
    }
    let base_len = caller_chain
        .iter()
        .position(|entry| matches!(entry.role, Role::Proof | Role::Claim))
        .unwrap_or(caller_chain.len());
    if caller_chain[..base_len] != signoff.base {
        return Err(CheckError::SignoffChainMismatch);
    }
    let expanded = effective_chain(caller_chain.clone(), Some(&signoff))?;
    if expanded != caller_chain {
        return Err(CheckError::SignoffChainMismatch);
    }

    let list = parse_goals_list(&goals_text)?;
    let registry = match a.registry.as_deref() {
        Some(path) => Some(Registry::parse(&read_text("registry", path)?)?),
        None => None,
    };
    let source = DirSource::new(&a.store);
    let resolver = Resolver::new(&source);
    let options = LoadOptions {
        allow: None,
        withdrawn_logic: a.withdrawn_logic.clone(),
        goal_constants: list_constants(&list),
        registry: registry.as_ref(),
        max_unsigned_chain_bytes: None,
    };
    let loaded = load_chain(&resolver, &caller_chain, &options)?;
    if signoff.base_environment != Some(loaded.base_environment) {
        return Err(CheckError::SignoffBaseEnvironmentMismatch {
            expected: signoff
                .base_environment
                .map(|digest| digest.hex())
                .unwrap_or_default(),
            actual: loaded.base_environment.hex(),
        });
    }
    let goals = check_goals(&loaded, Some(&list), Some(&signoff))?;
    let goals_sha256 = aggregate(&goals, &loaded.base_environment);
    let loaded_chain: Vec<_> = loaded
        .files
        .iter()
        .map(|file| crate::control::ChainEntry {
            role: file.role,
            digest: file.digest,
        })
        .collect();
    if loaded_chain != caller_chain {
        return Err(CheckError::SignoffChainMismatch);
    }
    let dependency_closure = if let Some(claim_id) = a.dependency_closure.as_deref() {
        let mut selected = goals.iter().filter(|goal| goal.claim_id == claim_id);
        let goal = selected.next().ok_or(CheckError::DependencyClosureRefused(
            "claim id is not a checked final-Claim goal",
        ))?;
        if selected.next().is_some() {
            return Err(CheckError::DependencyClosureRefused(
                "claim id does not select exactly one checked goal",
            ));
        }
        let mut budget = ClosureBudget::default();
        let refs = checked_goal_closure(&loaded, goal, &mut budget)?;
        Some(summarize_closure(&loaded, claim_id, &refs, &mut budget)?)
    } else {
        None
    };

    Ok(control_binding_diagnostic_with_closure(
        ControlBindingDiagnostic {
            raw_control_digests,
            profile,
            caller_chain: &caller_chain,
            base: &signoff.base,
            loaded: &loaded,
            goals: &goals,
            goals_sha256,
        },
        dependency_closure.as_ref(),
    )
    .render())
}

/// Run the tool on `args` (without the program name).
pub fn run(args: &[String]) -> Outcome {
    let parsed = match parse_args(args) {
        Ok(a) => a,
        Err(e) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("pif-check: {e}\n{USAGE}"),
            }
        }
    };
    match check(&parsed) {
        Ok(line) => Outcome {
            code: 0,
            stdout: format!("{line}\n"),
            stderr: String::new(),
        },
        Err(e) => Outcome {
            code: if e == CheckError::Unvetted { 3 } else { 1 },
            stdout: format!("{}\n", error_report(&e).render()),
            stderr: String::new(),
        },
    }
}

//! Putting it together: one component, one package (UI95 section 7.2), the
//! three pilots, and the reconciliation pass over the whole repository.

use std::collections::{BTreeMap, BTreeSet};

use mosaic_package_manifest::MosaicPackage;

use crate::contract::{with_contract, MAX_CONTRACT_BYTES};
use crate::diag::{cap, suggest, Code, Diagnostic};
use crate::files::{join, read_text, BaseRevision, Entry, ReadError, SourceTree};
use crate::sources::{self, Sources, MAX_SOURCE_BYTES};
use crate::{checklist, names};

const MANIFEST: &str = "mosaic-package.toml";

/// Where the pilot contracts live until bricks C3, C5 and C6 move each to
/// `src/<Export>.warrant` in its package: `(package directory, export,
/// contract)`, from the repository root.
pub const PILOTS: [(&str, &str, &str); 3] = [
    (
        "code/packages/mosaic/mosaic-pkg-toolkit",
        "Button",
        "code/specs/contracts/mosaic-pilot-button/mosaic-pilot-button.warrant",
    ),
    (
        "code/packages/mosaic/mosaic-pkg-toolkit",
        "SegmentedControl",
        "code/specs/contracts/mosaic-pilot-segmented-control/mosaic-pilot-segmented-control.warrant",
    ),
    (
        "code/packages/mosaic/mosaic-pkg-toolkit",
        "Accordion",
        "code/specs/contracts/mosaic-pilot-accordion/mosaic-pilot-accordion.warrant",
    ),
];

/// Where Mosaic packages live, for reconciliation.
pub const PACKAGE_ROOTS: [&str; 2] = ["code/packages/mosaic", "code/programs/mosaic"];
const CONTRACTS_ROOT: &str = "code/specs/contracts";

/// The files of one component, already read.
#[derive(Debug, Clone)]
pub struct ComponentFiles {
    pub package: String,
    pub export: String,
    pub contract_path: String,
    pub contract: Vec<u8>,
    pub sources: Sources,
    /// `(path, text)` of `<Export>.stories.json`.
    pub stories: Option<(String, String)>,
}

/// What a run found, and what it did not do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    /// Checks that were skipped. A skipped check is "not run", never a pass.
    pub not_run: Vec<String>,
    /// Contracts that were checked, as `package/Export`.
    pub checked: Vec<String>,
    /// Whether a package checked here has a `[contracts]` section.
    pub adopted: bool,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// The report as it leaves the library: findings capped per file.
    fn capped(mut self) -> Report {
        self.diagnostics = cap(self.diagnostics);
        self
    }

    fn absorb(&mut self, other: Report) {
        self.diagnostics.extend(other.diagnostics);
        self.not_run.extend(other.not_run);
        self.checked.extend(other.checked);
        self.adopted |= other.adopted;
    }
}

/// The stack the parsers are given. Their recursion-depth caps were measured
/// on 2 MiB threads; on a 1 MiB thread a deeply nested layout overflows before
/// the cap is reached, which aborts the process instead of reporting. So the
/// gate does not depend on its caller's stack.
const PARSE_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Check one component's contract against its sources.
pub fn check_component(files: &ComponentFiles) -> Vec<Diagnostic> {
    cap(all_findings(files))
}

fn all_findings(files: &ComponentFiles) -> Vec<Diagnostic> {
    let not_run = || {
        vec![unreadable(
            &files.contract_path,
            "the check could not be run",
        )]
    };
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(PARSE_STACK_BYTES)
            .spawn_scoped(scope, || check_here(files))
            .map_or_else(
                |_| not_run(),
                |worker| worker.join().unwrap_or_else(|_| not_run()),
            )
    })
}

fn check_here(files: &ComponentFiles) -> Vec<Diagnostic> {
    let declared = match sources::extract(&files.sources) {
        Ok(declared) => declared,
        Err(problems) => return problems,
    };
    let mut out = Vec::new();
    let stories = files
        .stories
        .as_ref()
        .map(|(p, t)| (p.as_str(), t.as_str()));
    with_contract(
        &files.contract_path,
        &files.contract,
        &mut out,
        |contract, out| {
            names::check(contract, &declared, out);
            if contract.typed {
                checklist::check(
                    contract,
                    &declared,
                    &files.package,
                    &files.export,
                    stories,
                    out,
                );
            }
        },
    );
    out
}

fn unreadable(path: &str, why: &str) -> Diagnostic {
    Diagnostic::file(Code::C100, path, why)
}

/// Read the files of `export` from the package in `package_dir`, with the
/// contract at `contract_path`.
pub fn load_component(
    tree: &dyn SourceTree,
    package_dir: &str,
    package: &str,
    export: &str,
    contract_path: &str,
) -> Result<ComponentFiles, Vec<Diagnostic>> {
    let mut problems = Vec::new();
    let src = join(package_dir, "src");
    let read = |path: &str, problems: &mut Vec<Diagnostic>| match read_text(
        tree,
        path,
        MAX_SOURCE_BYTES,
    ) {
        Ok(text) => text,
        Err(why) => {
            problems.push(unreadable(path, &why));
            String::new()
        }
    };
    let file = |suffix: &str| join(&src, &format!("{export}.{suffix}"));
    let mil_path = file("mil");
    let mil = (mil_path.clone(), read(&mil_path, &mut problems));
    let mll_path = file("mll");
    let mll = (mll_path.clone(), read(&mll_path, &mut problems));

    let mut themes = BTreeMap::new();
    match tree.list(&src) {
        Ok(entries) => {
            for Entry { name, .. } in entries {
                let Some(middle) = name
                    .strip_prefix(&format!("{export}."))
                    .and_then(|rest| rest.strip_suffix("msl"))
                else {
                    continue;
                };
                let path = join(&src, &name);
                match middle
                    .strip_suffix('.')
                    .filter(|t| !t.is_empty() && !t.contains('.'))
                {
                    Some(theme) => {
                        themes.insert(
                            theme.to_string(),
                            (path.clone(), read(&path, &mut problems)),
                        );
                    }
                    None => problems.push(Diagnostic::file(
                        Code::C101,
                        &path,
                        "a style file is named `<Export>.<theme>.msl`",
                    )),
                }
            }
        }
        Err(e) => problems.push(unreadable(&src, e.describe())),
    }

    let stories_path = file("stories.json");
    let stories = match tree.read(&stories_path, MAX_SOURCE_BYTES) {
        Err(ReadError::NotFound) => None,
        _ => Some((stories_path.clone(), read(&stories_path, &mut problems))),
    };
    let contract = match tree.read(contract_path, MAX_CONTRACT_BYTES) {
        Ok(bytes) => bytes,
        Err(e) => {
            problems.push(unreadable(contract_path, e.describe()));
            Vec::new()
        }
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(ComponentFiles {
        package: package.to_string(),
        export: export.to_string(),
        contract_path: contract_path.to_string(),
        contract,
        sources: Sources { mil, mll, themes },
        stories,
    })
}

fn check_one(
    tree: &dyn SourceTree,
    package_dir: &str,
    package: &str,
    export: &str,
    contract_path: &str,
    report: &mut Report,
) {
    match load_component(tree, package_dir, package, export, contract_path) {
        Ok(files) => {
            report.diagnostics.extend(all_findings(&files));
            report.checked.push(format!("{package}/{export}"));
        }
        Err(problems) => report.diagnostics.extend(problems),
    }
}

fn manifest(tree: &dyn SourceTree, path: &str) -> Result<MosaicPackage, Diagnostic> {
    let text = read_text(tree, path, MAX_SOURCE_BYTES).map_err(|why| unreadable(path, &why))?;
    mosaic_package_manifest::parse(&text).map_err(|e| unreadable(path, &e.to_string()))
}

/// The `missing` list may only shrink from what it was at the merge base.
fn ratchet(
    package_dir: &str,
    manifest_path: &str,
    current: &MosaicPackage,
    base: &dyn BaseRevision,
    report: &mut Report,
) {
    let fail = |code, message: String| Diagnostic::file(code, manifest_path, &message);
    let then = match base.manifest(package_dir) {
        Ok(then) => then,
        Err(e) => {
            report.diagnostics.push(fail(
                Code::C100,
                format!("the merge base could not be read: {}", e.0),
            ));
            return;
        }
    };
    // A package that did not exist may list nothing: it starts with contracts.
    let (allowed, adopted) = match &then {
        None => (BTreeSet::new(), false),
        Some(text) => match mosaic_package_manifest::parse(text) {
            Ok(old) => match old.contracts {
                Some(c) => (c.missing.into_iter().collect(), true),
                // First adoption: what existed then may be listed.
                None => (
                    old.components.exports.into_iter().collect::<BTreeSet<_>>(),
                    false,
                ),
            },
            Err(e) => {
                report.diagnostics.push(fail(
                    Code::C100,
                    format!("the manifest at the merge base does not parse: {e}"),
                ));
                return;
            }
        },
    };
    let Some(contracts) = &current.contracts else {
        if adopted {
            report.diagnostics.push(fail(
                Code::C111,
                "`[contracts]` was removed; once adopted it stays".to_string(),
            ));
        }
        return;
    };
    for name in &contracts.missing {
        if !allowed.contains(name) {
            report.diagnostics.push(fail(
                Code::C111,
                format!(
                    "`missing` grew: `{name}` is a new entry; a new export starts with a contract"
                ),
            ));
        }
    }
}

/// UI95 section 7.2 for one package. `base` is `None` when the caller has no
/// merge base to compare with; the report then says the ratchet was not run.
pub fn check_package(
    tree: &dyn SourceTree,
    package_dir: &str,
    base: Option<&dyn BaseRevision>,
) -> Report {
    package_report(tree, package_dir, base).capped()
}

fn package_report(
    tree: &dyn SourceTree,
    package_dir: &str,
    base: Option<&dyn BaseRevision>,
) -> Report {
    let mut report = Report::default();
    let manifest_path = join(package_dir, MANIFEST);
    let package = match manifest(tree, &manifest_path) {
        Ok(package) => package,
        Err(d) => {
            report.diagnostics.push(d);
            return report;
        }
    };
    let name = package.package.name.clone();
    let src = join(package_dir, "src");
    let in_src = match tree.list(&src) {
        Ok(entries) => entries,
        Err(ReadError::NotFound) => Vec::new(),
        Err(e) => {
            report.diagnostics.push(unreadable(&src, e.describe()));
            return report;
        }
    };
    let warrants: BTreeSet<&str> = in_src
        .iter()
        .filter_map(|e| e.name.strip_suffix(".warrant"))
        .collect();
    match base {
        Some(base) => ratchet(package_dir, &manifest_path, &package, base, &mut report),
        None if package.contracts.is_some() => report.not_run.push(format!(
            "{name}: the shrink-only check of `missing`: not run (no merge base given)"
        )),
        None => {}
    }
    let Some(contracts) = &package.contracts else {
        if warrants.is_empty() {
            report.not_run.push(format!(
                "{name}: contract gate: not run (no `[contracts]` in {MANIFEST})"
            ));
        } else {
            report.diagnostics.push(Diagnostic::file(
                Code::C109,
                &manifest_path,
                "the package has a .warrant file but no `[contracts]` section",
            ));
        }
        return report;
    };

    report.adopted = true;

    let listed: Vec<&str> = package
        .components
        .exports
        .iter()
        .map(String::as_str)
        .collect();
    let exports: BTreeSet<&str> = listed.iter().copied().collect();
    let missing: BTreeSet<&str> = contracts.missing.iter().map(String::as_str).collect();
    for stray in warrants.iter().filter(|w| !exports.contains(*w)) {
        report.diagnostics.push(Diagnostic::file(
            Code::C101,
            &join(&src, &format!("{stray}.warrant")),
            &format!(
                "orphan contract: the package exports no `{stray}`{}",
                suggest(stray, &listed)
            ),
        ));
    }
    for entry in missing.iter().filter(|m| !exports.contains(*m)) {
        report.diagnostics.push(Diagnostic::file(
            Code::C101,
            &manifest_path,
            &format!(
                "`missing` lists `{entry}`, which is not an export{}",
                suggest(entry, &listed)
            ),
        ));
    }
    for export in &listed {
        match (warrants.contains(export), missing.contains(export)) {
            (true, true) => report.diagnostics.push(Diagnostic::file(
                Code::C111,
                &manifest_path,
                &format!("`missing` lists `{export}`, which has a contract"),
            )),
            (false, false) => report.diagnostics.push(Diagnostic::file(
                Code::C110,
                &manifest_path,
                &format!(
                    "export `{export}` has no src/{export}.warrant and is not listed in `missing`"
                ),
            )),
            _ => {}
        }
        if warrants.contains(export) {
            let contract = join(&src, &format!("{export}.warrant"));
            check_one(tree, package_dir, &name, export, &contract, &mut report);
        }
    }
    report
}

/// The pilot contracts, where they are today.
pub fn check_pilots(tree: &dyn SourceTree) -> Report {
    pilot_report(tree).capped()
}

fn pilot_report(tree: &dyn SourceTree) -> Report {
    let mut report = Report::default();
    for (package_dir, export, contract) in PILOTS {
        let manifest_path = join(package_dir, MANIFEST);
        match manifest(tree, &manifest_path) {
            Ok(package) if package.components.exports.iter().any(|e| e == export) => {
                check_one(
                    tree,
                    package_dir,
                    &package.package.name,
                    export,
                    contract,
                    &mut report,
                );
            }
            Ok(_) => report.diagnostics.push(Diagnostic::file(
                Code::C101,
                &manifest_path,
                &format!("the pilot `{export}` is not exported"),
            )),
            Err(d) => report.diagnostics.push(d),
        }
    }
    report
}

/// The whole-repository pass for a full build of `main`: every package, orphan
/// pilot contracts, and (through each check) one prelude in every contract.
pub fn reconcile(tree: &dyn SourceTree) -> Report {
    let mut report = Report::default();
    let mut packages = 0;
    for root in PACKAGE_ROOTS {
        let entries = match tree.list(root) {
            Ok(entries) => entries,
            Err(e) => {
                report.diagnostics.push(unreadable(root, e.describe()));
                continue;
            }
        };
        let mut dirs: Vec<String> = entries
            .into_iter()
            .filter(|e| e.is_dir)
            .map(|e| join(root, &e.name))
            .collect();
        dirs.sort();
        for dir in dirs {
            match tree.read(&join(&dir, MANIFEST), MAX_SOURCE_BYTES) {
                Err(ReadError::NotFound) => {}
                _ => {
                    packages += 1;
                    report.absorb(package_report(tree, &dir, None));
                }
            }
        }
    }
    // A pass that looked at nothing has shown nothing.
    if packages == 0 {
        report
            .diagnostics
            .push(unreadable(".", "no Mosaic package was found"));
    }
    match tree.list(CONTRACTS_ROOT) {
        Ok(entries) => {
            for e in entries {
                let dir = join(CONTRACTS_ROOT, &e.name);
                let mapped = PILOTS
                    .iter()
                    .any(|(_, _, c)| c.starts_with(&format!("{dir}/")));
                if e.is_dir && e.name.starts_with("mosaic-pilot-") && !mapped {
                    report.diagnostics.push(Diagnostic::file(
                        Code::C101,
                        &dir,
                        "orphan contract directory: no pilot mapping names it",
                    ));
                }
            }
        }
        Err(e) => report
            .diagnostics
            .push(unreadable(CONTRACTS_ROOT, e.describe())),
    }
    report.absorb(pilot_report(tree));
    report.capped()
}

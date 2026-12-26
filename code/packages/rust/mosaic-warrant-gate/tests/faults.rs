//! Fault simulation: every way the files, the merge base or the contract can
//! be wrong ends in a diagnostic, never in "conforms". The host is faked
//! through the two injected interfaces; nothing here touches a disk.

mod common;

use std::collections::BTreeMap;

use common::{button, contract_text, report};
use mosaic_warrant_gate::contract::MAX_CONTRACT_BYTES;
use mosaic_warrant_gate::sources::MAX_SOURCE_BYTES;
use mosaic_warrant_gate::{
    check_component, check_package, check_pilots, reconcile, BaseError, BaseRevision, Code,
    ComponentFiles, Entry, ReadError, Report, SourceTree,
};

const PKG: &str = "code/packages/mosaic/mosaic-pkg-toolkit";

/// Files in a map. A path in `broken` fails that way instead.
#[derive(Default, Clone)]
struct MemTree {
    files: BTreeMap<String, Vec<u8>>,
    broken: BTreeMap<String, ReadError>,
}

impl SourceTree for MemTree {
    // `max` is ignored on purpose: a tree that returns too much is one of the
    // faults.
    fn read(&self, path: &str, _max: usize) -> Result<Vec<u8>, ReadError> {
        if let Some(e) = self.broken.get(path) {
            return Err(*e);
        }
        self.files.get(path).cloned().ok_or(ReadError::NotFound)
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>, ReadError> {
        if let Some(e) = self.broken.get(dir) {
            return Err(*e);
        }
        let prefix = format!("{dir}/");
        let mut out = BTreeMap::new();
        for path in self.files.keys() {
            if let Some(rest) = path.strip_prefix(&prefix) {
                let (name, deeper) = rest.split_once('/').unwrap_or((rest, ""));
                out.insert(name.to_string(), !deeper.is_empty());
            }
        }
        if out.is_empty() {
            return Err(ReadError::NotFound);
        }
        Ok(out
            .into_iter()
            .map(|(name, is_dir)| Entry { name, is_dir })
            .collect())
    }
}

struct Base(Result<Option<String>, &'static str>);

impl BaseRevision for Base {
    fn manifest(&self, _package_dir: &str) -> Result<Option<String>, BaseError> {
        self.0.clone().map_err(|e| BaseError(e.to_string()))
    }
}

fn manifest(exports: &str, contracts: &str) -> String {
    format!(
        "[package]\nname = \"mosaic-pkg-toolkit\"\nversion = \"0.1.0\"\n\
         description = \"d\"\nlicense = \"MIT\"\n[components]\nexports = [{exports}]\n\
         [kernel]\nversion = \"1\"\n{contracts}"
    )
}

fn contracts(missing: &str) -> String {
    format!("[contracts]\nwarrant = \"1\"\nmissing = [{missing}]\n")
}

/// A package that has adopted contracts, with the Button pilot in its final
/// place, `src/Button.warrant`.
fn adopted() -> MemTree {
    let b = button();
    let mut tree = MemTree::default();
    let mut put = |path: &str, text: &[u8]| {
        tree.files.insert(format!("{PKG}/{path}"), text.to_vec());
    };
    put(
        "mosaic-package.toml",
        manifest("\"Button\", \"Card\"", &contracts("\"Card\"")).as_bytes(),
    );
    put("src/Button.warrant", &b.contract);
    for (path, text) in [&b.sources.mil, &b.sources.mll]
        .into_iter()
        .chain(b.sources.themes.values())
        .chain(b.stories.iter())
    {
        put(path, text.as_bytes());
    }
    tree
}

fn set_manifest(tree: &mut MemTree, text: &str) {
    tree.files.insert(
        format!("{PKG}/mosaic-package.toml"),
        text.as_bytes().to_vec(),
    );
}

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn an_adopted_package_passes_and_checks_the_contract_in_src() {
    let base = Base(Ok(Some(manifest("\"Button\", \"Card\"", ""))));
    let r = check_package(&adopted(), PKG, Some(&base));
    assert!(r.passed(), "{}", report(&r.diagnostics));
    assert_eq!(r.checked, ["mosaic-pkg-toolkit/Button"]);
    assert!(r.not_run.is_empty(), "{:?}", r.not_run);
}

#[test]
fn without_a_merge_base_the_ratchet_says_it_was_not_run() {
    let r = check_package(&adopted(), PKG, None);
    assert!(r.passed());
    assert!(
        r.not_run.iter().any(|l| l.contains("not run")),
        "{:?}",
        r.not_run
    );
}

#[test]
fn an_unadopted_package_says_not_run_unless_it_holds_a_contract() {
    let mut tree = adopted();
    set_manifest(&mut tree, &manifest("\"Button\"", ""));
    let r = check_package(&tree, PKG, None);
    assert_eq!(codes(&r), [Code::C109]);
    tree.files.remove(&format!("{PKG}/src/Button.warrant"));
    let r = check_package(&tree, PKG, None);
    assert!(r.passed() && r.checked.is_empty());
    assert!(r.not_run[0].contains("contract gate: not run"));
}

#[test]
fn the_manifest_gate() {
    let cases = [
        ("\"Button\", \"Card\", \"New\"", "\"Card\"", Code::C110),
        ("\"Button\", \"Card\"", "\"Card\", \"Button\"", Code::C111),
        ("\"Button\", \"Card\"", "\"Card\", \"Crad\"", Code::C101),
        ("\"Card\"", "\"Card\"", Code::C101),
    ];
    for (exports, missing, code) in cases {
        let mut tree = adopted();
        set_manifest(&mut tree, &manifest(exports, &contracts(missing)));
        let r = check_package(&tree, PKG, None);
        assert!(
            codes(&r).contains(&code),
            "{exports} / {missing}: {:?}",
            r.diagnostics
        );
    }
}

#[test]
fn missing_only_shrinks() {
    let old = |exports, contracts_text: &str| Base(Ok(Some(manifest(exports, contracts_text))));
    let grew = |base: Base| codes(&check_package(&adopted(), PKG, Some(&base)));
    // Grown against an adopted base.
    assert_eq!(
        grew(old("\"Button\", \"Card\"", &contracts(""))),
        [Code::C111]
    );
    // First adoption may list only what existed.
    assert_eq!(grew(old("\"Button\"", "")), [Code::C111]);
    // A new package lists nothing.
    assert_eq!(grew(Base(Ok(None))), [Code::C111]);
    // An adopted section may not be removed.
    let mut tree = adopted();
    tree.files.remove(&format!("{PKG}/src/Button.warrant"));
    set_manifest(&mut tree, &manifest("\"Button\", \"Card\"", ""));
    let base = old("\"Button\", \"Card\"", &contracts("\"Card\""));
    assert_eq!(codes(&check_package(&tree, PKG, Some(&base))), [Code::C111]);
}

#[test]
fn a_merge_base_that_cannot_be_read_is_not_a_pass() {
    for base in [
        Base(Err("git is missing")),
        Base(Ok(Some("[[[".to_string()))),
    ] {
        let r = check_package(&adopted(), PKG, Some(&base));
        assert_eq!(codes(&r), [Code::C100], "{:?}", r.diagnostics);
    }
}

/// Every file of the adopted package, broken in every way.
#[test]
fn every_broken_file_is_reported() {
    let good = adopted();
    let mut cases = 0;
    for path in good.files.keys() {
        let bytes = good.files[path].clone();
        let limit = if path.ends_with(".warrant") {
            MAX_CONTRACT_BYTES
        } else {
            MAX_SOURCE_BYTES
        };
        let mut oversized = bytes.clone();
        oversized.resize(limit + 1, b' ');
        let mut not_utf8 = bytes.clone();
        not_utf8.insert(bytes.len() / 2, 0xFF);
        let mut faulty = Vec::new();
        for text in [
            oversized,
            not_utf8,
            Vec::new(),
            bytes[..bytes.len() / 2].to_vec(),
        ] {
            let mut tree = good.clone();
            tree.files.insert(path.clone(), text);
            faulty.push(tree);
        }
        for error in [
            ReadError::Unreadable,
            ReadError::TooLarge,
            ReadError::NotFound,
        ] {
            let mut tree = good.clone();
            tree.broken.insert(path.clone(), error);
            faulty.push(tree);
        }
        for (kind, tree) in faulty.iter().enumerate() {
            let r = check_package(tree, PKG, None);
            assert!(!r.passed(), "{path}: fault {kind} passed");
            cases += 1;
        }
    }
    assert_eq!(cases, 7 * 7);
}

/// A contract cut anywhere before its last claim group is refused. (Cutting
/// only trailing claims of the last group cannot be seen: the format has no
/// end marker.)
#[test]
fn a_truncated_contract_is_refused_up_to_the_last_claim_group() {
    let files = button();
    let text = contract_text(&files);
    let last_group = text.find("claim hostile_").expect("hostile claims");
    let mut cuts = 0;
    let mut at = 0;
    // Every sixteenth line boundary: each cut is a whole check of the component.
    for (n, line) in text[..last_group].split_inclusive('\n').enumerate() {
        if n % 16 != 0 {
            at += line.len();
            continue;
        }
        let cut = ComponentFiles {
            contract: text.as_bytes()[..at].to_vec(),
            ..files.clone()
        };
        assert!(!check_component(&cut).is_empty(), "cut at byte {at}");
        at += line.len();
        cuts += 1;
    }
    assert!(cuts > 15, "{cuts}");
}

#[test]
fn a_directory_that_cannot_be_listed_is_reported() {
    let mut tree = adopted();
    tree.broken
        .insert(format!("{PKG}/src"), ReadError::Unreadable);
    assert_eq!(codes(&check_package(&tree, PKG, None)), [Code::C100]);
}

#[test]
fn a_pilot_naming_a_package_that_does_not_exist_fails() {
    let r = check_pilots(&MemTree::default());
    assert_eq!(codes(&r), [Code::C100; 3]);
    assert!(r.checked.is_empty());
}

#[test]
fn a_contract_naming_another_package_is_refused() {
    let mut files = button();
    files.contract = contract_text(&files)
        .replace("mosaic_pkg_toolkit_Button", "mosaic_pkg_nothing_Button")
        .into_bytes();
    let found = check_component(&files);
    assert!(
        found.iter().any(|d| d.code == Code::C101),
        "{}",
        report(&found)
    );
}

#[test]
fn reconciliation_that_finds_nothing_to_look_at_fails() {
    assert!(!reconcile(&MemTree::default()).passed());
}

#[test]
fn reconciliation_reports_an_unmapped_pilot_directory_and_a_bad_package() {
    let mut tree = adopted();
    tree.files.insert(
        "code/specs/contracts/mosaic-pilot-nobody/x.warrant".to_string(),
        Vec::new(),
    );
    set_manifest(&mut tree, &manifest("\"Button\", \"Card\"", &contracts("")));
    let r = reconcile(&tree);
    let all = report(&r.diagnostics);
    assert!(all.contains("orphan contract directory"), "{all}");
    assert!(codes(&r).contains(&Code::C110), "{all}");
}

/// Deeply nested input on a 1 MiB stack: a diagnostic, not an abort.
#[test]
fn deep_nesting_does_not_exhaust_a_small_stack() {
    let base = button();
    let deep = |open: &str, close: &str| format!("{}{}", open.repeat(3_000), close.repeat(3_000));
    let mut cases: Vec<(&str, ComponentFiles)> = Vec::new();
    let mut files = base.clone();
    files.sources.mil.1 = format!("component Button {{ slot a : {} ; }}", deep("list<", ">"));
    cases.push(("mil", files));
    let mut files = base.clone();
    files.sources.mll.1 = format!("layout Button {{ {} }}", deep("Box [ a ] { ", "}"));
    cases.push(("mll", files));
    let mut files = base.clone();
    files.sources.themes.get_mut("light").expect("light").1 =
        format!("style Button {{ {} }}", deep("part a { ", "}"));
    cases.push(("msl", files));
    let mut files = base.clone();
    files.contract = format!(
        "{}\nmodel deep : Int = {}\n",
        contract_text(&base),
        deep("(", ")")
    )
    .into_bytes();
    cases.push(("warrant", files));
    let mut files = base.clone();
    files.stories.as_mut().expect("stories").1 = deep("[", "]");
    cases.push(("stories", files));
    for (kind, files) in cases {
        let found = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || check_component(&files))
            .expect("spawn")
            .join()
            .expect("no panic");
        assert!(!found.is_empty(), "{kind}");
    }
}

#[test]
fn a_style_file_that_names_no_theme_is_refused() {
    let mut tree = adopted();
    tree.files
        .insert(format!("{PKG}/src/Button.msl"), b"style Button {}".to_vec());
    let r = check_package(&tree, PKG, None);
    assert_eq!(codes(&r), [Code::C101], "{:?}", r.diagnostics);
}

/// 15,000 exports with no contract: findings are capped, and no suggestion is
/// sought among that many, so this is not quadratic.
#[test]
fn a_very_long_export_list_stays_fast_and_capped() {
    let names = |prefix: &str| {
        (0..15_000)
            .map(|i| format!("\"{prefix}{i}\""))
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut tree = MemTree::default();
    tree.files.insert(
        format!("{PKG}/mosaic-package.toml"),
        manifest(&names("C"), &contracts(&names("D"))).into_bytes(),
    );
    let started = std::time::Instant::now();
    let r = check_package(&tree, PKG, None);
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    assert_eq!(r.diagnostics.len(), 51);
    assert_eq!(
        r.diagnostics[50].message,
        "and 29950 more findings in this file"
    );
}

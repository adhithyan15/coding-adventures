//! Built-ins used together (SAFEX23 §1, SFX-C1: composition never weakens a
//! check). These pin what a user can and cannot do with them.

use safex_lang::{compile_with, Diagnostics, LoadError, ModuleId, ModuleLoader, Modules};
use safex_std::{lock, CompiledPattern, StdLoader, BUILT_INS};

fn compile_from(
    loader: &dyn ModuleLoader,
    uses: &[&str],
    steps: &str,
) -> Result<CompiledPattern, Diagnostics> {
    let mut source = String::new();
    for name in uses {
        let b = safex_std::BuiltIn::named(name).unwrap();
        source.push_str(&format!("use {name} from \"{}\"\n", b.module()));
    }
    source.push_str(&format!("\npattern p:\n    whole text\n{steps}"));
    let lock = lock();
    compile_with(
        &source,
        None,
        &Default::default(),
        &Default::default(),
        &Modules::from_loader(loader).pinned(&lock),
    )
}

fn compile(uses: &[&str], steps: &str) -> Result<CompiledPattern, Diagnostics> {
    compile_from(&StdLoader::new(), uses, steps)
}

fn codes(uses: &[&str], steps: &str) -> Vec<&'static str> {
    let e = compile(uses, steps).expect_err("refused");
    e.0.iter().map(|d| d.code.as_str()).collect()
}

/// Every built-in in one pattern, within the default budgets.
#[test]
fn all_of_them_at_once() {
    let names: Vec<&str> = BUILT_INS.iter().map(|b| b.name()).collect();
    let steps: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| format!("    capture c{i}: {n}\n    \"\\n\"\n"))
        .collect();
    let pattern = compile(&names, &steps).unwrap_or_else(|e| panic!("{e}"));
    assert!(!pattern.is_match("nothing").unwrap());
}

/// A built-in with captures cannot be repeated (`SFX-CAP-002`, SAFEX23 §4);
/// one without can, each `NAME_text` variant included.
#[test]
fn only_built_ins_without_captures_repeat() {
    let mut refused = Vec::new();
    for b in BUILT_INS {
        let steps = format!("    {}, repeated, separated by \" \"\n", b.name());
        if let Err(e) = compile(&[b.name()], &steps) {
            assert!(
                e.0.iter().all(|d| d.code.as_str() == "SFX-CAP-002"),
                "{}: {e}",
                b.name()
            );
            refused.push(b.name());
        }
    }
    assert_eq!(
        refused,
        [
            "email_address",
            "dot_atom_email_address",
            "full_date",
            "full_time",
            "date_time",
            "semantic_version",
            "http_url",
            "mime_type",
        ]
    );
}

/// A built-in that looks ahead or behind cannot go inside `after`
/// (`SFX-IR-003`, SAFEX21 §3.4).
#[test]
fn a_window_cannot_hold_a_window() {
    assert!(codes(&["host_name"], "    after host_name\n    \"x\"\n").contains(&"SFX-IR-003"));
}

/// A split that appears only where two pieces meet is found (SAFEX23 §5).
#[test]
fn ambiguity_at_a_seam_is_found() {
    let steps = "    capture n: digits\n    capture peer: ipv4_address\n";
    let found = codes(&["ipv4_address"], steps);
    assert!(found.contains(&"SFX-AMBIG-001"), "{found:?}");
}

/// A loader answering with other text for a built-in is refused by the lock.
#[test]
fn the_lock_refuses_altered_text() {
    struct Altered;
    impl ModuleLoader for Altered {
        fn load(&self, id: &ModuleId, max: usize) -> Result<Vec<u8>, LoadError> {
            let mut bytes = StdLoader::new().load(id, max)?;
            bytes.push(b'\n');
            Ok(bytes)
        }
    }
    let e = compile_from(&Altered, &["ipv4_address"], "    ipv4_address\n").expect_err("refused");
    assert!(e.0.iter().any(|d| d.code.as_str() == "SFX-MOD-004"), "{e}");
}

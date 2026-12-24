//! Built-ins used together (SAFEX23 §1, SFX-C1: composition never weakens a
//! check). These pin what a user can and cannot do with them.

use safex_lang::{compile_with, Diagnostics, LoadError, ModuleId, ModuleLoader, Modules};
use safex_std::{lock, BuiltIn, CompiledPattern, StdLoader, BUILT_INS};

fn compile_from(
    loader: &dyn ModuleLoader,
    uses: &[&str],
    steps: &str,
) -> Result<CompiledPattern, Diagnostics> {
    let mut source = String::new();
    for name in uses {
        let b = BuiltIn::named(name).unwrap();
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
/// one without can, each `NAME_text` variant included. The list is split at a
/// line break, which no built-in's item can hold.
#[test]
fn only_built_ins_without_captures_repeat() {
    let mut refused = Vec::new();
    for b in BUILT_INS {
        let steps = format!("    {}, repeated, separated by \"\\n\"\n", b.name());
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

/// What may stand inside `after`, `before` and `not before` (SAFEX22 §5).
/// A built-in that captures, or that itself looks ahead or behind, is refused
/// with `SFX-IR-003` (SAFEX21 §3.4). Of the rest, `before` and `after` take
/// only those of bounded length (`SFX-LIM-003`).
#[test]
fn which_built_ins_fit_in_a_window() {
    let (mut fits, mut unbounded, mut forbidden) = (Vec::new(), Vec::new(), Vec::new());
    for b in BUILT_INS {
        let name = b.name();
        let outcomes: Vec<Vec<&str>> = [
            format!("    after {name}\n    \"x\"\n"),
            format!("    \"x\"\n    before {name}\n    any number of any character\n"),
            format!("    \"x\"\n    not before {name}\n    any number of any character\n"),
        ]
        .iter()
        .map(|steps| match compile(&[name], steps) {
            Ok(_) => Vec::new(),
            Err(e) => {
                let mut codes: Vec<&str> = e.0.iter().map(|d| d.code.as_str()).collect();
                codes.dedup();
                codes
            }
        })
        .collect();
        assert!(
            outcomes.iter().all(|o| *o == outcomes[0]),
            "{name}: {outcomes:?}"
        );
        match outcomes[0].as_slice() {
            [] => fits.push(name),
            ["SFX-LIM-003"] => unbounded.push(name),
            ["SFX-IR-003"] => forbidden.push(name),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(
        fits,
        ["ipv4_address", "uuid", "versioned_uuid", "hex_colour"]
    );
    assert_eq!(
        unbounded,
        [
            "email_address_text",
            "dot_atom_email_address_text",
            "full_time_text",
            "semantic_version_text",
            "unsigned_integer",
            "integer",
            "decimal_number",
            "json_number",
        ]
    );
    assert_eq!(
        forbidden,
        [
            // Every built-in that captures, and the variants that look
            // ahead or behind, with `host_name`.
            "email_address",
            "dot_atom_email_address",
            "full_date",
            "full_date_text",
            "full_time",
            "date_time",
            "date_time_text",
            "semantic_version",
            "host_name",
            "http_url",
            "http_url_text",
            "mime_type",
            "mime_type_text",
        ]
    );
}

/// The exported snippets of the modules are the built-ins and no others:
/// every other snippet is private. The exports are read from each module as
/// `safex-lang` parses it, and counted, so that a test which finds none fails.
#[test]
fn every_exported_snippet_is_a_built_in() {
    let mut exported = Vec::new();
    for (module, text) in safex_std::MODULES {
        let file = safex_lang::parse(text, &Default::default())
            .unwrap_or_else(|e| panic!("{module}: {e}"));
        for snippet in file.snippets.iter().filter(|s| !s.private) {
            let name = snippet.name.text.as_str();
            let found = BuiltIn::named(name).map(BuiltIn::module);
            assert_eq!(found, Some(*module), "{module} exports {name}");
            exported.push(name.to_owned());
        }
    }
    exported.sort_unstable();
    let mut built_ins: Vec<&str> = BUILT_INS.iter().map(BuiltIn::name).collect();
    built_ins.sort_unstable();
    assert!(!exported.is_empty());
    assert_eq!(exported, built_ins);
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

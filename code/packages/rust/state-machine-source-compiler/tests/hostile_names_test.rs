//! A definition file is untrusted text, and a control machine's names become
//! Rust source. So a name is either a plain identifier or the definition is
//! refused; nothing is escaped into shape.
//!
//! Numbered properties:
//!
//! - **N1** a `control/v1` name outside `state_machine::names` is refused by
//!   the reader, with a typed error, wherever it appears.
//! - **N2** whatever the generator accepts, rustc compiles.
//! - **N3** no input text panics the reader or the generator.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use state_machine::analysis::{self, Finding};
use state_machine::names::{is_identifier, MAX_IDENTIFIER_BYTES};
use state_machine::{MachineKind, StateDefinition, StateMachineDefinition, TransitionDefinition};
use state_machine_markup_deserializer::{from_states_toml, StateMachineMarkupError};
use state_machine_markup_json_deserializer::{from_states_json, StateMachineMarkupJsonError};
use state_machine_source_compiler::{to_rust_source, StateMachineSourceError};

const TOML: &str = include_str!("fixtures/lease.states.toml");
const JSON: &str = include_str!("fixtures/lease.states.json");

fn quoted(name: &str) -> String {
    let mut out = String::from("\"");
    for c in name.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The fixture with every use of the name `old` replaced by `new`.
fn renamed(fixture: &str, old: &str, new: &str) -> String {
    fixture
        .replace("\r\n", "\n")
        .replace(&format!("\"{old}\""), &quoted(new))
}

/// One name of each kind that the fixture uses: machine, state, event, guard,
/// effect.
const KINDS: [&str; 5] = ["lease", "acked", "claim", "attempts_left", "requeue"];

fn hostile_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "a,}pub fn evil(){}enum Z{b",
        "a\"b",
        "a\\",
        "{",
        "}",
        "a'b",
        "a\nfn evil() {}",
        "a\rb",
        "a//",
        "a/*",
        "*/a",
        "<!--a",
        "a```",
        "needs pairing",
        "requeue(1)",
        "r#type",
        "$any",
        "1a",
        "_a",
        "-a",
        "a.b",
        "a\u{0}b",
        "l\u{435}ase",   // Cyrillic e
        "le\u{200b}ase", // zero width space
        "a\u{202e}b",    // right-to-left override
        "\u{ff41}",      // full width a
        "",
    ]
    .map(String::from)
    .to_vec();
    names.push("a".repeat(MAX_IDENTIFIER_BYTES + 1));
    names.push("a".repeat(100_000));
    names
}

#[test]
fn a_state_name_cannot_inject_code() {
    let source = renamed(TOML, "acked", "a,}pub fn evil(){}enum Z{b");
    assert_eq!(
        from_states_toml(&source),
        Err(StateMachineMarkupError::InvalidName {
            field: "states.id".into(),
            name: "a,}pub fn evil(){}enum Z{b".into(),
        })
    );
}

#[test]
fn every_hostile_name_is_refused_wherever_it_appears() {
    for name in hostile_names() {
        for old in KINDS {
            // Both readers; some are refused by an earlier rule (empty, size),
            // which is as good.
            assert!(
                from_states_toml(&renamed(TOML, old, &name)).is_err(),
                "{old} -> {name:.40?}"
            );
            assert!(
                from_states_json(&renamed(JSON, old, &name)).is_err(),
                "{old} -> {name:.40?}"
            );
        }
    }
    let refused = from_states_json(&renamed(JSON, "claim", "a b"));
    assert!(matches!(
        refused,
        Err(StateMachineMarkupJsonError::Validation(
            StateMachineMarkupError::InvalidName { .. }
        ))
    ));
    // The message quotes and truncates.
    let long = from_states_toml(&renamed(TOML, "acked", &"a b".repeat(100))).unwrap_err();
    assert!(long.to_string().len() < 160, "{long}");
}

/// The generator does not rely on a reader having run.
#[test]
fn a_hand_built_definition_is_refused_too() {
    for name in hostile_names() {
        let mut definition = from_states_toml(TOML).unwrap();
        definition.name = name.clone();
        assert!(to_rust_source(&definition).is_err(), "{name:.40?}");
        assert!(analysis::check(&definition).contains(&Finding::BadName { name }));
    }
}

#[test]
fn drawing_a_hand_built_bad_name_panics_instead_of_emitting_it() {
    let mut definition = from_states_toml(TOML).unwrap();
    definition.name = "a -->\n```".into();
    assert!(catch_unwind(|| analysis::to_mermaid(&definition)).is_err());
}

/// References are pasted too: each must be refused, not only declarations.
#[test]
fn a_hand_built_bad_reference_is_refused_and_not_drawn() {
    let edits: [fn(&mut StateMachineDefinition, String); 7] = [
        |d, b| d.initial = Some(b),
        |d, b| d.transitions[0].from = b,
        |d, b| d.transitions[0].to = vec![b],
        |d, b| d.transitions[0].on = Some(b),
        |d, b| d.transitions[0].guard = Some(b),
        |d, b| d.refusals[0].from = b,
        |d, b| d.refusals[0].on = b,
    ];
    for edit in edits {
        let mut definition = from_states_toml(TOML).unwrap();
        edit(&mut definition, "a -->\n```".into());
        assert!(to_rust_source(&definition).is_err());
        assert!(catch_unwind(|| analysis::to_mermaid(&definition)).is_err());
    }
}

/// A rejection lists a bounded number of findings, however many there are.
#[test]
fn a_rejection_is_bounded() {
    let mut definition = from_states_toml(TOML).unwrap();
    definition
        .alphabet
        .extend((0..4000).map(|i| format!("e{i}")));
    let Err(StateMachineSourceError::Rejected { findings }) = to_rust_source(&definition) else {
        panic!("expected a rejection");
    };
    assert!(findings.len() <= 257, "{}", findings.len());
}

#[test]
fn the_longest_legal_name_is_accepted() {
    let name = "a".repeat(MAX_IDENTIFIER_BYTES);
    let definition = from_states_toml(&renamed(TOML, "acked", &name)).unwrap();
    assert!(to_rust_source(&definition).is_ok());
}

/// N1, with the grammar written a second time as the oracle.
#[test]
fn property_the_reader_accepts_exactly_the_grammar() {
    fn oracle(name: &str) -> bool {
        let ok = |c: char| "-_".contains(c) || c.is_ascii_alphanumeric();
        (1..=128).contains(&name.len())
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.chars().all(ok)
    }
    let verdict = check_property(
        3,
        &options(4000),
        |rng| Ok(random_name(rng)),
        |name| {
            let read = from_states_toml(&renamed(TOML, "requeue", name));
            is_identifier(name) == oracle(name) && read.is_ok() == oracle(name)
        },
        |name, _| (name, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
    // Failing mutant: a grammar that also allows spaces is noticed.
    let mutant = check_property(
        3,
        &options(4000),
        |rng| Ok(random_name(rng)),
        |name| oracle(&name.replace(' ', "_")) == oracle(name),
        |name, _| (name, 0),
    );
    assert!(matches!(mutant, Verdict::Fail { .. }));
}

/// N3: mutated definition files through reader and generator.
#[test]
fn fuzz_reader_and_generator() {
    let corpus = vec![
        TOML.as_bytes().to_vec(),
        JSON.as_bytes().to_vec(),
        renamed(TOML, "acked", "a}{\"b").into_bytes(),
    ];
    let report = fuzz_target(
        &corpus,
        &FuzzOptions {
            max_iterations: if cfg!(debug_assertions) {
                5_000
            } else {
                100_000
            },
            seed: 22_776,
            max_input_len: 4096,
            base_energy: 16,
        },
        |input, coverage| {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let text = String::from_utf8_lossy(input);
                for definition in [from_states_toml(&text).ok(), from_states_json(&text).ok()]
                    .into_iter()
                    .flatten()
                {
                    let Ok(source) = to_rust_source(&definition) else {
                        continue;
                    };
                    // What was accepted has no name that could be code.
                    if definition.profile.as_deref() == Some("control/v1") {
                        assert!(definition.states.iter().all(|s| is_identifier(&s.id)));
                        assert!(definition.alphabet.iter().all(|e| is_identifier(e)));
                        assert!(source.contains("pub const TABLE"));
                    }
                }
            }));
            coverage.record_edge(input.len() % 512);
            match outcome {
                Ok(()) => FuzzOutcome::Pass,
                Err(_) => FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["state-machine".into()],
                },
            }
        },
    );
    assert!(
        report.is_clean(),
        "{:?}",
        report
            .crashes
            .first()
            .map(|c| String::from_utf8_lossy(&c.minimal_input).into_owned())
    );
}

// ---------------------------------------------------------------------------
// N2: compile what was accepted
// ---------------------------------------------------------------------------

/// Legal names that are keywords, clash after casing, or look odd.
const AWKWARD: &[&str] = &[
    "self",
    "Self",
    "ALL",
    "aLL",
    "all",
    "type",
    "fn",
    "crate",
    "State",
    "Event",
    "Guard",
    "Effect",
    "Spec",
    "TABLE",
    "Symbol",
    "Table",
    "Row",
    "name",
    "from_name",
    "Some",
    "None",
    "Ok",
    "a-b",
    "a_b",
    "a--b",
    "z-",
    "Z_",
    "x9",
    "abstract",
    "gen",
    "union",
    "str",
];

fn options(num_tests: usize) -> PbtOptions {
    PbtOptions {
        num_tests,
        max_retries: 10,
        max_shrink_steps: 0,
        is_ci: false,
    }
}

fn random_name(rng: &mut SplitMix64) -> String {
    const PIECES: &[&str] = &[
        "a", "Z", "q", "0", "_", "-", " ", "\"", "}", "{", "/", "*", "\n", "'", "(", ".", "$",
        "\u{435}", "\u{202e}",
    ];
    if rng.next_u64().is_multiple_of(4) {
        return AWKWARD[(rng.next_u64() as usize) % AWKWARD.len()].to_string();
    }
    let length = rng.next_u64() % 6;
    (0..length)
        .map(|_| PIECES[(rng.next_u64() as usize) % PIECES.len()])
        .collect()
}

/// A complete `control/v1` machine over the given names: a ring through the
/// states on the first event, every other pair refused.
fn ring(states: &[String], events: &[String]) -> String {
    let mut text = format!(
        "format = \"state-machine/v1\"\nname = \"ring\"\nkind = \"transducer\"\n\
         profile = \"control/v1\"\ninitial = {}\nalphabet = [{}]\n",
        quoted(&states[0]),
        events
            .iter()
            .map(|e| quoted(e))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (index, state) in states.iter().enumerate() {
        text.push_str(&format!("\n[[states]]\nid = {}\n", quoted(state)));
        if index == 0 {
            text.push_str("initial = true\nfinal = true\n");
        }
    }
    for (index, state) in states.iter().enumerate() {
        let next = &states[(index + 1) % states.len()];
        for (number, event) in events.iter().enumerate() {
            let pair = format!("from = {}\non = {}\n", quoted(state), quoted(event));
            if number == 0 {
                text.push_str(&format!(
                    "\n[[transitions]]\n{pair}to = {}\nactions = [{}]\n",
                    quoted(next),
                    quoted(state)
                ));
            } else {
                text.push_str(&format!("\n[[refusals]]\n{pair}"));
            }
        }
    }
    text
}

/// Modules for everything the generator accepts.
fn accepted_modules() -> Vec<String> {
    let mut modules = Vec::new();
    let mut add = |source: Result<String, StateMachineSourceError>| {
        if let Ok(source) = source {
            modules.push(source);
        }
    };
    // Each awkward name alone, in every kind of position.
    for name in AWKWARD {
        for old in KINDS {
            if let Ok(definition) = from_states_toml(&renamed(TOML, old, name)) {
                add(to_rust_source(&definition));
            }
        }
    }
    // Random mixtures, legal and not.
    let mut rng = SplitMix64::new(7);
    for _ in 0..1500 {
        let mut pick = |n: u64| -> Vec<String> {
            (0..1 + rng.next_u64() % n)
                .map(|_| random_name(&mut rng))
                .collect()
        };
        let (states, events) = (pick(3), pick(2));
        if let Ok(definition) = from_states_toml(&ring(&states, &events)) {
            add(to_rust_source(&definition));
        }
    }
    // Machines whose names are data, not identifiers: quoted into literals.
    for text in [
        "a\u{202e}b",
        "a\u{2066}b",
        "\u{200f}",
        "a\nb",
        "a\rb",
        "\"}{",
    ] {
        let mut definition = StateMachineDefinition::new(format!("m {text}"), MachineKind::Dfa);
        definition.initial = Some(text.to_string());
        definition.alphabet = vec![text.to_string()];
        definition.states = vec![StateDefinition {
            initial: true,
            accepting: true,
            ..StateDefinition::new(text)
        }];
        definition.transitions = vec![TransitionDefinition::new(
            text,
            Some(text.to_string()),
            vec![text.to_string()],
        )];
        add(to_rust_source(&definition));
    }
    modules
}

/// N2. All accepted modules go into one crate, so rustc runs once.
#[test]
fn property_everything_accepted_compiles() {
    let modules = accepted_modules();
    assert!(modules.len() > 100, "only {} accepted", modules.len());
    let mut library = String::from("#![allow(non_camel_case_types, dead_code)]\n");
    for (index, module) in modules.iter().enumerate() {
        // `//!` comments are only legal at the top of a file or inline module.
        library.push_str(&format!("pub mod m{index} {{\n{module}}}\n"));
    }
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("accepted-compiles");
    fs::create_dir_all(root.join("src")).unwrap();
    let core = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../state-machine");
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname = \"accepted-compiles\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nstate-machine = {{ path = '{}' }}\n\n[workspace]\n",
            core.display()
        ),
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), library).unwrap();
    let output = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--quiet", "--target-dir"])
        .arg(root.join("target"))
        .current_dir(&root)
        .output()
        .expect("cargo runs: a skipped compile would prove nothing");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(4000)
            .collect::<String>()
    );
}

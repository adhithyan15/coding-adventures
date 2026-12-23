//! The capture-free variants, `NAME_text` for each built-in `NAME` that
//! captures. A built-in with captures cannot be repeated (`SFX-CAP-002`), so
//! without these "a list of emails" could not be written.
//!
//! The claim is that a variant recognises **exactly** the language of the
//! built-in it is named after. Three things are checked:
//!
//! ```text
//!   lower both to IR ──▶ remove the capture nodes ──▶ the same tree
//!   the built-in's oracle ──▶ differential on the variant
//!   the two patterns ──▶ the same answer on the same texts
//! ```
//!
//! A capture only records what its child matched, so equal trees mean equal
//! languages. That rests on `lower_ir` being what `compile` runs, which is
//! `safex-lang`'s claim and is not proved; the other two legs do not use it.

mod support;

use safex_lang::safex_vm::ir::{NodeId, NodeKind, Pattern};
use safex_lang::{compile_with, lower_ir, Modules, Options, Parameters};
use safex_std::{lock, BuiltIn, CompiledPattern, StdLoader, BUILT_INS};
use support::{
    accepts, exhaustive, explains_clean, explains_with_unchecked_warnings, generate, linear,
    oracles, whole, Rng,
};

type Oracle = fn(&str) -> bool;

/// Every built-in that captures, with its oracle, texts near which to look
/// (accepted and not), and the pieces to edit them with.
const PAIRS: &[(&str, Oracle, &[&str], &[&str])] = &[
    (
        "email_address",
        oracles::email_address,
        &["a@b", "john.doe+x@ex-ample.co", ".a..@b.c", "a@-b"],
        &["a", "1", ".", "-", "@", "+", "_", " ", "é", "abcdefgh"],
    ),
    (
        "dot_atom_email_address",
        oracles::dot_atom_email_address,
        &["a@b", "john.doe+x@ex-ample.co", ".a..@b.c", "a.b@c-d"],
        &["a", "1", ".", "-", "@", "+", "_", " ", "é", "abcdefgh"],
    ),
    (
        "full_date",
        oracles::full_date,
        &["2000-02-29", "1900-02-28", "2024-04-30", "2023-12-31"],
        &["0", "1", "2", "3", "4", "9", "-", "02", "29", "31", " "],
    ),
    (
        "full_time",
        oracles::full_time,
        &["23:20:50.52Z", "00:00:00+00:00", "23:59:60-23:59"],
        &["0", "2", "5", "6", ":", ".", "Z", "z", "+", "-", " "],
    ),
    (
        "date_time",
        oracles::date_time,
        &["1985-04-12T23:20:50.52Z", "2000-02-29t00:00:00-08:00"],
        &["0", "2", "3", "9", "-", ":", "T", "Z", "+", ".", " ", "29"],
    ),
    (
        "semantic_version",
        oracles::semantic_version,
        &["0.0.0", "1.2.3-alpha.1+build.5", "1.0.0-0a.01a+001"],
        &["0", "1", "a", "-", "+", ".", "01", " ", "é"],
    ),
    (
        "http_url",
        oracles::http_url,
        &[
            "http://a",
            "HTTPS://ex-ample.com:65535/p?q#f",
            "http://192.0.2.1:/%41",
        ],
        &[
            "a", "1", "5", ".", "-", "--", "/", ":", "?", "#", "%", "@", " ", "é",
        ],
    ),
    (
        "mime_type",
        oracles::mime_type,
        &[
            "text/html",
            "text/html; charset=utf-8",
            "a/b;x=\"y\\\"\" ;; z=1",
        ],
        &["a", "/", ";", "=", "\"", "\\", " ", "\t", "é", "\u{100}"],
    ),
];

/// The tree as text, without captures. A sequence inside a sequence is
/// written as one, since a capture may be all that separated them.
fn shape(pattern: &Pattern, at: NodeId, out: &mut Vec<String>) {
    let node = |id: NodeId| &pattern.nodes[id.0].kind;
    let one = |id: NodeId| {
        let mut inner = Vec::new();
        shape(pattern, id, &mut inner);
        format!("[{}]", inner.join(" "))
    };
    match node(at) {
        NodeKind::Capture { child, .. } => shape(pattern, *child, out),
        NodeKind::Seq(children) => {
            for &child in children {
                shape(pattern, child, out);
            }
        }
        NodeKind::Choice(children) => {
            let all: Vec<String> = children.iter().map(|&c| one(c)).collect();
            out.push(format!("choice{}", all.concat()));
        }
        NodeKind::Repeat {
            child,
            min,
            max,
            lazy,
        } => out.push(format!("repeat({min},{max:?},{lazy}){}", one(*child))),
        NodeKind::Context {
            behind,
            negated,
            child,
        } => out.push(format!("context({behind},{negated}){}", one(*child))),
        leaf @ (NodeKind::Literal { .. } | NodeKind::Set { .. } | NodeKind::Position(_)) => {
            out.push(format!("{leaf:?}"));
        }
        other => panic!("a node this comparison does not know: {other:?}"),
    }
}

fn lowered(name: &str) -> String {
    let built_in = BuiltIn::named(name).unwrap_or_else(|| panic!("no built-in {name}"));
    let library = StdLoader::new();
    let lock = lock();
    let pattern = lower_ir(
        &built_in.whole_text_source(),
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&library).pinned(&lock),
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut out = Vec::new();
    shape(&pattern, pattern.root, &mut out);
    format!("{:?} {}", pattern.extent, out.join(" "))
}

/// The variants are exactly one for each built-in that captures.
#[test]
fn there_is_one_for_each_built_in_that_captures() {
    let capturing: Vec<&str> = BUILT_INS
        .iter()
        .map(BuiltIn::name)
        .filter(|name| {
            !whole(name)
                .checked
                .capture_names()
                .iter()
                .all(|c| c.len() < 2)
        })
        .collect();
    let paired: Vec<&str> = PAIRS.iter().map(|p| p.0).collect();
    assert_eq!(capturing, paired);
    for name in paired {
        // The only capture left is the one `BuiltIn` itself puts round it.
        let text = whole(&format!("{name}_text"));
        assert_eq!(text.checked.capture_names().len(), 1, "{name}_text");
    }
}

#[test]
fn the_trees_are_the_same_without_captures() {
    for &(name, ..) in PAIRS {
        assert_eq!(lowered(name), lowered(&format!("{name}_text")), "{name}");
    }
    // Control: two that differ only in the local part are told apart.
    assert_ne!(
        lowered("email_address_text"),
        lowered("dot_atom_email_address_text")
    );
}

#[test]
fn the_same_answer_as_the_built_in_and_its_oracle() {
    const CASES: usize = 40_000;
    for &(name, oracle, seeds, pieces) in PAIRS {
        let capturing = whole(name);
        let free = whole(&format!("{name}_text"));
        let mut rng = Rng(0x5AFE_57D0_0000_0002);
        let (mut yes, mut no) = (0, 0);
        for text in seeds
            .iter()
            .map(|s| (*s).to_owned())
            .chain((0..CASES).map(|_| generate(&mut rng, seeds, pieces)))
        {
            let found = accepts(&free, &text);
            assert_eq!(found, accepts(&capturing, &text), "{name}: {text:?}");
            assert_eq!(found, oracle(&text), "{name} oracle: {text:?}");
            if found {
                yes += 1;
            } else {
                no += 1;
            }
        }
        assert!(yes > CASES / 40 && no > CASES / 10, "{name}: {yes} / {no}");
        println!("{name}_text: {} texts, {yes} accepted, {no} rejected, 0 disagreements with {name} or the oracle", yes + no);
    }
}

fn list(item: &str, separator: &str) -> CompiledPattern {
    let module = BuiltIn::named(item)
        .unwrap_or_else(|| panic!("no built-in {item}"))
        .module();
    let source = format!(
        "use {item} from \"{module}\"\n\npattern list:\n    whole text\n    \
         {item}, repeated, separated by \"{separator}\"\n"
    );
    let library = StdLoader::new();
    let lock = lock();
    compile_with(
        &source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&library).pinned(&lock),
    )
    .unwrap_or_else(|e| panic!("{item}: {e}"))
}

#[test]
fn a_list_of_emails_and_a_list_of_versions() {
    let emails = list("email_address_text", ", ");
    for (text, expected) in [
        ("a@b", true),
        ("a@b.co, john+x@ex-ample.org, .c.@d", true),
        ("a@b,c@d", false),
        ("a@b, ", false),
        ("a@b, c", false),
        ("", false),
    ] {
        assert_eq!(accepts(&emails, text), expected, "{text:?}");
    }
    let versions = list("semantic_version_text", ", ");
    for (text, expected) in [
        ("1.0.0", true),
        ("1.0.0, 2.0.0-rc.1+b.5, 0.0.1-a-b", true),
        ("1.0.0, 2.0", false),
        ("1.0.0,2.0.0", false),
        ("1.0.0, 01.0.0", false),
    ] {
        assert_eq!(accepts(&versions, text), expected, "{text:?}");
    }
    // A long list, to the item: the work stays with the text.
    let many = vec!["a@b.co"; 20_000].join(", ");
    assert!(accepts(&emails, &many));
    assert!(!accepts(&emails, &format!("{many}, x")));
}

/// Every string over small alphabets, for the variants whose built-in is swept
/// that way.
#[test]
fn every_short_string() {
    let cases: [(&str, Oracle, &str, usize); 4] = [
        ("email_address_text", oracles::email_address, "a.-@", 9),
        (
            "dot_atom_email_address_text",
            oracles::dot_atom_email_address,
            "a.-@",
            9,
        ),
        (
            "semantic_version_text",
            oracles::semantic_version,
            "01a.-+",
            8,
        ),
        ("mime_type_text", oracles::mime_type, "a/;= \"", 8),
    ];
    for (name, oracle, alphabet, length) in cases {
        let alphabet: Vec<char> = alphabet.chars().collect();
        exhaustive(name, oracle, &alphabet, length);
    }
}

#[test]
fn they_explain_as_unambiguous_and_linear() {
    for &(name, ..) in PAIRS {
        let text = format!("{name}_text");
        if name == "http_url" {
            explains_with_unchecked_warnings(&text);
        } else {
            explains_clean(&text);
        }
    }
}

#[test]
fn hostile_inputs_stay_linear() {
    for &(name, _, seeds, _) in PAIRS {
        let text = format!("{name}_text");
        for (label, unit) in [("letters", "a"), ("seeds", seeds[0]), ("non-ASCII", "é")] {
            linear(label, &text, |n| unit.repeat(n / unit.len()));
        }
    }
}

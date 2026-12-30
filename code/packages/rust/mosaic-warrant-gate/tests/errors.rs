//! One case per refusal the other suites do not reach: each edit of the
//! Button or SegmentedControl pilot, and the code it must be refused with.

mod common;

use common::{button, contract_text, report, segmented};
use mosaic_warrant_gate::{check_component, Code, ComponentFiles};

fn refused(files: ComponentFiles, code: Code, says: &str) {
    let found = check_component(&files);
    assert!(
        found
            .iter()
            .any(|d| d.code == code && d.message.contains(says)),
        "{code:?} `{says}` not in:\n{}",
        report(&found)
    );
}

fn contract(files: &ComponentFiles, old: &str, new: &str) -> ComponentFiles {
    let text = contract_text(files);
    assert!(text.contains(old), "nothing to edit: {old}");
    ComponentFiles {
        contract: text.replacen(old, new, 1).into_bytes(),
        ..files.clone()
    }
}

fn appended(files: &ComponentFiles, more: &str) -> ComponentFiles {
    ComponentFiles {
        contract: format!("{}\n{more}\n", contract_text(files)).into_bytes(),
        ..files.clone()
    }
}

fn mil(files: &ComponentFiles, old: &str, new: &str) -> ComponentFiles {
    let mut files = files.clone();
    assert!(files.sources.mil.1.contains(old), "nothing to edit: {old}");
    files.sources.mil.1 = files.sources.mil.1.replacen(old, new, 1);
    files
}

fn stories(files: &ComponentFiles, text: &str) -> ComponentFiles {
    let mut files = files.clone();
    files.stories.as_mut().expect("stories").1 = text.to_string();
    files
}

fn proposed_line(files: &ComponentFiles, contains: &str) -> String {
    contract_text(files)
        .lines()
        .find(|l| l.contains("--| [VER04aa]") && l.contains(contains))
        .expect("a proposed line")
        .to_string()
}

#[test]
fn rosters_and_their_types() {
    let b = button();
    let part = proposed_line(&b, "of mosaic.part");
    refused(
        contract(&b, &part, &format!("{part}\n{part}")),
        Code::C101,
        "appears twice",
    );
    refused(
        contract(&b, &part, &part.replace("variant Part ", "variant Bit ")),
        Code::C105,
        "must be the type `Part`",
    );
    refused(
        contract(&b, &part, &format!("{part} | n\"#button\"")),
        Code::C101,
        "listed twice",
    );
    let theme = proposed_line(&b, "of mosaic.theme");
    refused(
        contract(
            &b,
            &theme,
            &theme.replace("variant Theme ", "variant Part "),
        ),
        Code::C105,
        "two rosters use the type",
    );
}

#[test]
fn a_stand_in_whose_fields_differ_from_its_proposed_line() {
    let s = segmented();
    refused(contract(&s, "(index: Int", "(index: Text"), Code::C104, "");
}

#[test]
fn examples_and_fixtures_that_do_not_hold() {
    let b = button();
    refused(
        appended(&b, "  example model_wrong:\n    1 == 2"),
        Code::C109,
        "is false",
    );
    refused(
        appended(&b, "  example render_nothing:\n    1 == 1"),
        Code::C109,
        "calls no operation",
    );
}

#[test]
fn types_a_contract_cannot_express() {
    let b = button();
    refused(
        mil(&b, "slot label", "slot extra : node ;\n  slot label"),
        Code::C104,
        "cannot express",
    );
    let mut other = button();
    other.sources.mll.1 = other
        .sources
        .mll
        .1
        .replacen("layout Button", "layout Other", 1);
    refused(other, Code::C100, "different components");
}

#[test]
fn a_twin_too_many() {
    let b = button();
    let text = contract_text(&b);
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("model story_") && l.contains("-- [VER04l] t\""))
        .expect("a twinned line");
    refused(
        contract(&b, line, &format!("{line}, t\"extra\"")),
        Code::C106,
        "twins",
    );
}

#[test]
fn a_style_file_without_a_theme_name_is_refused_on_load() {
    // `check_component` takes themes by name; the file-name rule is the
    // loader's, covered through `check_pilots` in `faults`. Here: no theme
    // files at all.
    let mut b = button();
    b.sources.themes.clear();
    assert!(!check_component(&b).is_empty());
}

#[test]
fn stories_of_the_wrong_shape() {
    let b = button();
    let good = b.stories.as_ref().expect("stories").1.clone();
    let cases: [(&str, Code, &str); 8] = [
        ("{", Code::C100, "not valid JSON"),
        ("[]", Code::C108, "exactly one key"),
        ("{\"stories\": [], \"x\": 1}", Code::C108, "exactly one key"),
        ("{\"stories\": []}", Code::C108, "no stories"),
        ("{\"stories\": [1]}", Code::C108, "exactly `name` and `fixtures`"),
        (
            "{\"stories\": [{\"name\": \"No Such\", \"fixtures\": {}}]}",
            Code::C108,
            "has no `story_no_such` model",
        ),
        (
            "{\"stories\": [{\"name\": \"Primary\", \"fixtures\": {}}, {\"name\": \"Primary\", \"fixtures\": {}}]}",
            Code::C108,
            "two stories",
        ),
        (
            "{\"stories\": [{\"name\": \"primary\", \"fixtures\": {}}]}",
            Code::C108,
            "spelt differently",
        ),
    ];
    for (text, code, says) in cases {
        refused(stories(&b, text), code, says);
    }
    refused(
        stories(&b, &good.replacen("\"label\":", "\"labl\":", 1)),
        Code::C101,
        "labl",
    );
    refused(
        stories(
            &b,
            &good.replacen("\"label\":", "\"label\": \"x\", \"label\":", 1),
        ),
        Code::C108,
        "",
    );
}

#[test]
fn a_header_that_is_not_v1() {
    let b = button();
    refused(
        contract(
            &b,
            "\nwarrant mosaic_pkg_toolkit_Button v1",
            "\nwarrant mosaic_pkg_toolkit_Button v2",
        ),
        Code::C100,
        "the contract does not",
    );
}

#[test]
fn story_values_are_compared_by_type() {
    let s = segmented();
    let good = s.stories.as_ref().expect("stories").1.clone();
    assert!(good.contains("\"options\""), "the pilot story has a list");
    refused(
        stories(
            &s,
            &good.replacen("\"options\": [", "\"options\": [\"x\", ", 1),
        ),
        Code::C108,
        "differs",
    );
    let b = button();
    let good = b.stories.as_ref().expect("stories").1.clone();
    refused(
        stories(&b, &good.replace("\"disabled\": true", "\"disabled\": 1")),
        Code::C108,
        "differs",
    );
}

#[test]
fn a_list_of_numbers_and_one_of_bools_are_expressible_slots() {
    for ty in ["list<number>", "list<bool>"] {
        let b = button();
        let changed = mil(
            &b,
            "slot label",
            &format!("slot extra : {ty} ;\n  slot label"),
        );
        refused(changed, Code::C102, "extra");
    }
}

/// An event's payload must be one of the types a contract can spell (`Text`,
/// `Int`, `Bool`). A `color` payload is valid `.mil` but has no contract type
/// yet, so the gate refuses it rather than guess one.
#[test]
fn an_event_payload_a_contract_cannot_express() {
    refused(
        mil(
            &segmented(),
            "emit onSelect ( index : number )",
            "emit onSelect ( index : color )",
        ),
        Code::C104,
        "payload type a contract cannot express",
    );
}

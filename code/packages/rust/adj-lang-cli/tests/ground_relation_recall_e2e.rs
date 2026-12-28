//! A dictionary relation can be checked for a particular tuple. The same
//! query text can also be a hypothesis in a different vocabulary scope.

use logic_engine::ContentHash;
use serde_json::Value;
use std::fs;
use std::process::{Command, Output};

#[test]
fn an_unknown_relation_diagnostic_respects_sensitive_input() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("invalid-relation.adj");
    fs::write(
        &program,
        "dictionary papers { define recorded : relation from paper to entry }\n\
         use papers\nrelate private_predicate(paper, entry)\n",
    )
    .unwrap();
    for (setting, sensitive) in [("0", false), ("1", true)] {
        let output = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
            .arg(&program)
            .env("ADJ_SENSITIVE_INPUT", setting)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let error = report["error"].as_str().unwrap();
        if sensitive {
            assert_eq!(error, "[redacted]");
        } else {
            assert!(error.contains("UndefinedTerm") && error.contains("private_predicate"));
        }
    }
}

fn report(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("Adj emits a JSON report")
}

#[test]
fn ground_recall_checks_facts_and_rules_against_pinned_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let source = "The note records the paper.\nThe paper reports a finite model.";
    let warrant = "The paper reports a finite model.";
    let offset = source.find(warrant).unwrap();
    let hash = ContentHash::of(source.as_bytes()).as_hex().to_string();
    fs::write(dir.path().join(&hash), source).unwrap();
    let program = dir.path().join("papers.adj");
    fs::write(
        &program,
        format!(
            r#"
dictionary papers {{
    define paper : entity
    define description : entity
    define recorded : relation from paper to description
    define describes : relation from paper to description
}}
use papers
relate recorded(paper, note)
    quote "The note records the paper." at 0 snapshot "{hash}"
    source "test note"
rule {{
    head: describes(paper, finite_model)
    when: recorded(paper, note)
    quote "{warrant}" at {offset} snapshot "{hash}"
    source "test note"
}}
? recorded(paper, note)
? describes(paper, finite_model)
? describes(paper, unrelated_model)
"#
        ),
    )
    .unwrap();

    let result = report(
        Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
            .arg(&program)
            .output()
            .unwrap(),
    );
    assert!(result["ranked"].as_array().unwrap().is_empty());
    let recall = result["recall"].as_array().unwrap();
    assert_eq!(recall.len(), 3);
    for query in &recall[..2] {
        assert_eq!(query["abstained"], false);
        assert!(query["answers"][0]["bindings"]
            .as_object()
            .unwrap()
            .is_empty());
    }
    assert_eq!(
        recall[1]["answers"][0]["steps"][0]["quote"]["text"],
        warrant
    );
    assert_eq!(recall[2]["abstention"]["reason"], "no_grounded_support");

    let verified = report(
        Command::new(env!("CARGO_BIN_EXE_adj-verify"))
            .arg("--snapshots")
            .arg(dir.path())
            .arg(&program)
            .output()
            .unwrap(),
    );
    assert_eq!(verified["fully_verified"], true, "{verified}");
    assert_eq!(verified["totals"]["quotes_verified"], 3);
    assert_eq!(
        verified["unproven_queries"][0],
        "describes(paper, unrelated_model)"
    );
    assert!(verified["queries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|q| q["pass"] == "sld"));
}

#[test]
fn identical_ground_goals_use_their_own_dictionary_scope() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("scopes.adj");
    fs::write(
        &program,
        r#"
dictionary hypotheses { define recorded : hypothesis }
dictionary papers {
    define paper : entity
    define entry : entity
    define recorded : relation from paper to entry
}
use hypotheses
prior 0.8 for recorded(paper, entry)
? recorded(paper, entry)
rulebook paper_records {
    use papers
    relate recorded(paper, entry) source "test note"
    ? recorded(paper, entry)
}
"#,
    )
    .unwrap();
    let result = report(
        Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
            .arg(program)
            .output()
            .unwrap(),
    );
    assert_eq!(result["queries"].as_array().unwrap().len(), 2);
    assert_eq!(result["ranked"].as_array().unwrap().len(), 1);
    assert_eq!(result["ranked"][0]["posterior"], 0.8);
    assert_eq!(result["recall"].as_array().unwrap().len(), 1);
    assert_eq!(result["recall"][0]["abstained"], false);
}

#[test]
fn sensitive_recall_withholds_terms_bindings_and_source_text() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("sensitive.adj");
    let hash = ContentHash::of(b"private_quote").as_hex().to_string();
    fs::write(
        &program,
        format!(
            r#"
dictionary papers {{ define recorded : relation from paper to entry }}
use papers
relate recorded(private_paper, private_entry)
    source "private_source" locator "private_locator"
    cites "private_corroboration" locator "private_identifier"
    quote "private_quote" at 0 snapshot "{hash}"
? recorded(private_paper, private_entry)
? recorded($PrivateVariable, private_entry)
"#
        ),
    )
    .unwrap();
    let cli = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"));
        command.arg(&program).env("ADJ_SENSITIVE_INPUT", "1");
        command
    };
    let result = report(cli().output().unwrap());
    assert!(!result.to_string().contains("private_"), "{result}");
    assert!(!result.to_string().contains("PrivateVariable"), "{result}");
    let proof = &result["recall"][0]["answers"][0]["steps"][0];
    assert_eq!(proof["quote"]["text"], "[redacted]");
    assert_eq!(proof["quote"]["byte_offset"], 0);
    assert_eq!(
        result["recall"][1]["answers"][0]["bindings"]["binding_1"],
        "[redacted]"
    );
    assert_eq!(result["governing"][0]["answers"][0]["term"], "[redacted]");

    let explained = cli().arg("--explain").output().unwrap();
    let text = String::from_utf8(explained.stdout).unwrap();
    assert!(explained.status.success(), "{text}");
    assert!(text.contains("premise [redacted]"), "{text}");
    assert!(!text.contains("private_"), "{text}");
    assert!(!text.contains("PrivateVariable"), "{text}");
}

//! Offline, complete projection of separately source-built native observations.
//! The original observations and raw protocol frames remain inert evidence.
use coding_adventures_sha256::sha256_hex;
use safex_rosie::{compile, Options, Scope, UPSTREAM_COMMIT};
use serde_json::Value;
use std::ops::Range;

fn fields(value: &Value, names: &[&str]) {
    let got: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(got, names.iter().copied().collect());
}
fn span(value: &Value, text: &str) -> Option<Range<usize>> {
    if value.is_null() {
        return None;
    }
    let pair = value.as_array().unwrap();
    assert_eq!(pair.len(), 2);
    let start = usize::try_from(pair[0].as_u64().unwrap()).unwrap();
    let end = usize::try_from(pair[1].as_u64().unwrap()).unwrap();
    assert!(
        start < end
            && end <= text.len()
            && text.is_char_boundary(start)
            && text.is_char_boundary(end)
    );
    Some(start..end)
}
#[test]
fn all_retained_class_reference_cells_agree_under_explicit_scopes() {
    let raw = include_bytes!("../fixtures/r0c-official-parity.json");
    assert!(raw.len() < 2 * 1024 * 1024);
    assert_eq!(
        sha256_hex(raw),
        "38448055c619a54023c70ea1da18677c40233ebd64c00536ed57c2797fcd92d3"
    );
    let oracle: Value = serde_json::from_slice(raw).unwrap();
    fields(
        &oracle,
        &[
            "schema_version",
            "profile",
            "pattern_count",
            "scope_cells",
            "native_prefix_queries",
            "provenance",
            "patterns",
        ],
    );
    assert_eq!(oracle["schema_version"], 1);
    assert_eq!(oracle["profile"], "rosie-v1.4.1-r0c-ascii-class-raw-groups");
    assert_eq!(oracle["pattern_count"], 79);
    assert_eq!(oracle["scope_cells"], 36669);
    assert_eq!(oracle["native_prefix_queries"], 27609);
    let provenance = &oracle["provenance"];
    fields(
        provenance,
        &[
            "initial_cases_sha256",
            "runner_sha256",
            "host_runner_sha256",
            "upstream_commit",
            "tool_identity_sha256",
            "compiler_acquisition_sha256",
            "limits",
            "environment",
            "adapter_scope",
            "caveat",
            "full_observations_sha256",
            "projection_script_sha256",
            "projection_scope",
        ],
    );
    assert_eq!(provenance["upstream_commit"], UPSTREAM_COMMIT);
    let initial_raw = include_bytes!("../fixtures/r0c-independent-cases.json");
    assert_eq!(provenance["initial_cases_sha256"], sha256_hex(initial_raw));
    assert_eq!(
        provenance["tool_identity_sha256"],
        sha256_hex(include_bytes!(
            "../evidence/r0b-reference/build-identity.json"
        ))
    );
    assert!(provenance["compiler_acquisition_sha256"].is_null());
    assert_eq!(
        provenance["runner_sha256"],
        sha256_hex(include_bytes!("../evidence/r0c-reference/collect.py.txt"))
    );
    assert_eq!(
        provenance["host_runner_sha256"],
        sha256_hex(include_bytes!("../evidence/r0c-reference/host.py.txt"))
    );
    assert_eq!(
        provenance["projection_script_sha256"],
        sha256_hex(include_bytes!("../evidence/r0c-reference/project.py.txt"))
    );
    assert_eq!(
        provenance["full_observations_sha256"],
        "8760165c6fbafc67138cea993550fd29d89509cdc78ffa265248d2d997ad1498"
    );
    fields(
        &provenance["limits"],
        &[
            "input_bytes",
            "stdout_bytes",
            "stderr_bytes",
            "wall_seconds",
            "cpu_seconds",
            "address_space_bytes",
            "stack_bytes",
            "open_files",
            "file_bytes",
            "core_bytes",
        ],
    );
    assert_eq!(
        provenance["limits"],
        serde_json::json!({"input_bytes":1048576,"stdout_bytes":262144,"stderr_bytes":65536,"wall_seconds":5,"cpu_seconds":3,"address_space_bytes":536870912,"stack_bytes":8388608,"open_files":32,"file_bytes":1048576,"core_bytes":0})
    );
    fields(&provenance["environment"], &["LANG", "LC_ALL"]);
    assert_eq!(
        provenance["environment"],
        serde_json::json!({"LANG":"C.UTF-8","LC_ALL":"C.UTF-8"})
    );
    assert_eq!(provenance["adapter_scope"],"Rosie prefix native at UTF8 boundaries; WholeText filters end and Search chooses first prefix for fixed-width ASCII classes/literals only. Pomsky Rust outputs matched with regex1.13.1 under explicit anchored wrappers for AtStart/WholeText and unchanged Search.");
    assert_eq!(provenance["caveat"],"Finite synthetic functional evidence. Initial raw-membership disagreements retained. No full-language, usage, performance, sandbox or independent authenticity claim.");
    assert_eq!(provenance["projection_scope"],"Every original pattern/text/scope is present exactly once. Atoms are independently authored raw membership; zero original disagreements. Prefix raw traces remain in full frozen observations.");
    let initial: Value = serde_json::from_slice(initial_raw).unwrap();
    let patterns = oracle["patterns"].as_array().unwrap();
    let expected = initial["patterns"].as_array().unwrap();
    assert_eq!(patterns.len(), 79);
    assert_eq!(patterns.len(), expected.len());
    let mut ids = std::collections::BTreeSet::new();
    let mut cells = 0;
    for (case, expected) in patterns.iter().zip(expected) {
        fields(case, &["id", "source", "atoms", "texts"]);
        assert!(ids.insert(case["id"].as_str().unwrap()));
        for key in ["id", "source", "atoms"] {
            assert_eq!(case[key], expected[key]);
        }
        let texts = case["texts"].as_array().unwrap();
        let expected_texts = expected["texts"].as_array().unwrap();
        assert_eq!(texts.len(), expected_texts.len());
        for (scope, name) in [
            (Scope::AtStart, "at_start"),
            (Scope::WholeText, "whole_text"),
            (Scope::Search, "search"),
        ] {
            let compiled = compile(
                case["source"].as_str().unwrap(),
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            for (cell, expected_cell) in texts.iter().zip(expected_texts) {
                fields(cell, &["text", "observed_spans"]);
                fields(
                    &cell["observed_spans"],
                    &["at_start", "whole_text", "search"],
                );
                assert_eq!(cell["text"], expected_cell["text"]);
                assert_eq!(cell["observed_spans"], expected_cell["expected_spans"]);
                let text = cell["text"].as_str().unwrap();
                let expected = span(&cell["observed_spans"][name], text);
                assert_eq!(
                    compiled.find(text),
                    Ok(expected.clone()),
                    "{} {name} {text:?}",
                    case["id"]
                );
                assert_eq!(compiled.is_match(text), Ok(expected.is_some()));
                cells += 1;
            }
        }
    }
    assert_eq!(cells, 36669);
}

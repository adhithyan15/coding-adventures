//! Offline observations from a separately source-built pinned Rosie library.
//! This test never loads that library or runs a reference process. All original
//! bytes are hash-bound; the unchanged independent fixture predates execution.
use coding_adventures_sha256::sha256_hex;
use safex_rosie::{compile, Options, Scope, UPSTREAM_COMMIT};
use serde_json::Value;

fn fields(value: &Value, expected: &[&str]) {
    let got: std::collections::BTreeSet<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(got, expected.iter().copied().collect());
}
fn digest(value: &Value) {
    let value = value.as_str().unwrap();
    assert_eq!(value.len(), 64);
    assert!(value.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn frozen_source_built_rosie_observations_agree_with_checked_cpu_queries() {
    let raw = include_bytes!("../fixtures/r0b-official-observations.json");
    assert_eq!(
        sha256_hex(raw),
        "0b27d32a6a5338dae8cf3058a31320fdfa213bcc1fdd24c92f848d3fea7d7a56"
    );
    let oracle: Value = serde_json::from_slice(raw).unwrap();
    let model: Value =
        serde_json::from_str(include_str!("../fixtures/r0b-independent-cases.json")).unwrap();
    fields(
        &oracle,
        &[
            "schema_version",
            "profile",
            "provenance",
            "pattern_count",
            "scope_cells",
            "native_prefix_queries",
            "discrepancy_count",
            "discrepancies",
            "patterns",
        ],
    );
    assert_eq!(oracle["schema_version"], 1);
    assert_eq!(oracle["profile"], "rosie-v1.4.1-r0b-literal-raw-groups");
    assert_eq!(oracle["pattern_count"], 111);
    assert_eq!(oracle["scope_cells"], 5370);
    assert_eq!(oracle["native_prefix_queries"], 7996);
    assert_eq!(oracle["discrepancy_count"], 0);
    assert_eq!(oracle["discrepancies"].as_array().unwrap().len(), 0);
    let provenance = &oracle["provenance"];
    fields(
        provenance,
        &[
            "upstream_commit",
            "independent_cases_sha256",
            "build_identity_sha256",
            "runner_sha256",
            "limits",
            "environment",
            "native_api",
            "adapters",
            "caveat",
        ],
    );
    assert_eq!(provenance["upstream_commit"], UPSTREAM_COMMIT);
    assert_eq!(
        provenance["independent_cases_sha256"],
        sha256_hex(include_bytes!("../fixtures/r0b-independent-cases.json"))
    );
    assert_eq!(
        provenance["build_identity_sha256"],
        "a9d99774bc210a10ad7950ae0b7109d5c62464ff114a6aaff4650d970b7e13e0"
    );
    assert_eq!(
        provenance["runner_sha256"],
        "3893dfc16b6400dc561f339348db409cb2e6e2fb3917ba14c227117914b0c898"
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
    fields(&provenance["environment"], &["LANG", "LC_ALL"]);
    assert_eq!(provenance["environment"]["LC_ALL"], "C.UTF-8");
    assert_eq!(provenance["native_api"], "rosie_compile unchanged source; rosie_match2 json, startpos=offset+1,endpos=0,collect_times=0");
    let cases = oracle["patterns"].as_array().unwrap();
    let independent = model["patterns"].as_array().unwrap();
    assert_eq!(cases.len(), 111);
    let mut ids = std::collections::BTreeSet::new();
    let (mut queries, mut cells) = (0, 0);
    for (case, independent) in cases.iter().zip(independent) {
        fields(
            case,
            &[
                "id",
                "source",
                "compile",
                "texts",
                "input_sha256",
                "stdout_sha256",
                "stderr_sha256",
            ],
        );
        assert!(ids.insert(case["id"].as_str().unwrap()));
        assert_eq!(case["id"], independent["id"]);
        assert_eq!(case["source"], independent["source"]);
        for name in ["input_sha256", "stdout_sha256", "stderr_sha256"] {
            digest(&case[name]);
        }
        fields(
            &case["compile"],
            &[
                "api_status",
                "pattern_handle",
                "messages_utf8",
                "prefix_queries",
            ],
        );
        assert_eq!(case["compile"]["api_status"], 0);
        assert!(case["compile"]["pattern_handle"].as_u64().unwrap() > 0);
        assert_eq!(case["compile"]["messages_utf8"], "");
        let prefix = case["compile"]["prefix_queries"].as_array().unwrap();
        queries += prefix.len();
        for query in prefix {
            fields(
                query,
                &["api_status", "abend", "leftover", "raw_json", "span"],
            );
            assert_eq!(query["api_status"], 0);
            assert_eq!(query["abend"], 0);
            if let Some(encoded) = query["raw_json"].as_str() {
                let native: Value = serde_json::from_str(encoded).unwrap();
                assert_eq!(native["type"], "*");
                let start = native["s"].as_u64().unwrap() - 1;
                let end = native["e"].as_u64().unwrap() - 1;
                assert_eq!(query["span"], serde_json::json!([start, end]));
                assert_eq!(native["data"], independent["expected_literal"]);
            } else {
                assert!(query["span"].is_null());
            }
        }
        let texts = case["texts"].as_array().unwrap();
        assert_eq!(texts.len(), independent["texts"].as_array().unwrap().len());
        for (scope, key) in [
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
            for (text, authored) in texts.iter().zip(independent["texts"].as_array().unwrap()) {
                fields(text, &["text", "observed_spans", "prefix_query_range"]);
                fields(
                    &text["observed_spans"],
                    &["at_start", "whole_text", "search"],
                );
                assert_eq!(text["text"], authored["text"]);
                assert_eq!(text["observed_spans"][key], authored["expected_spans"][key]);
                let range = text["prefix_query_range"].as_array().unwrap();
                assert_eq!(range.len(), 2);
                assert!(range[0].as_u64().unwrap() < range[1].as_u64().unwrap());
                assert!(range[1].as_u64().unwrap() as usize <= prefix.len());
                let found = compiled.find(text["text"].as_str().unwrap()).unwrap();
                let encoded = found
                    .as_ref()
                    .map(|m| serde_json::json!([m.start, m.end]))
                    .unwrap_or(Value::Null);
                assert_eq!(
                    encoded, text["observed_spans"][key],
                    "{} / {key}",
                    case["id"]
                );
                assert_eq!(
                    compiled.is_match(text["text"].as_str().unwrap()),
                    Ok(found.is_some())
                );
                cells += 1;
            }
        }
    }
    assert_eq!((queries, cells), (7996, 5370));
}

//! Official compiler observations are fixtures, never our shipping translation.
//! A named Rust matcher and a separate literal model check both offered outputs.
use coding_adventures_sha256::sha256_hex;
use safex_pomsky::{compile, Options, Scope, MATCH_PROFILE};
use std::ops::Range;

fn model(literal: &str, text: &str, scope: Scope) -> Option<Range<usize>> {
    match scope {
        Scope::WholeText => (literal == text).then_some(0..text.len()),
        Scope::AtStart => text.starts_with(literal).then_some(0..literal.len()),
        Scope::Search => text.find(literal).map(|at| at..at + literal.len()),
    }
}
fn constrained(regex: &str, scope: Scope) -> String {
    match scope {
        Scope::WholeText => format!(r"\A(?:{regex})\z"),
        Scope::AtStart => format!(r"\A(?:{regex})"),
        Scope::Search => regex.to_owned(),
    }
}

#[test]
fn official_rust_flavor_outputs_and_independent_literal_model_agree_with_cpu_frontend() {
    const OBSERVED: &str = include_str!("../fixtures/p0b-oracle.json");
    assert_eq!(
        sha256_hex(OBSERVED.as_bytes()),
        "3e4c3572e80c8decf65523455de87fa3786a60c2df79f75947d44b3f5e157f55"
    );
    let fixture: serde_json::Value = serde_json::from_str(OBSERVED).unwrap();
    let raw: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/p0b-raw.json")).unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_count"], 148);
    assert_eq!(fixture["compiled"], 148);
    assert_eq!(fixture["compiler_refusals"], 0);
    assert_eq!(
        fixture["provenance"]["upstream_commit"],
        safex_pomsky::UPSTREAM_COMMIT
    );
    assert_eq!(fixture["provenance"]["version_stdout"], "pomsky 0.12.0\n");
    assert_eq!(raw.as_object().unwrap().len(), 148);
    let mut ids = std::collections::BTreeSet::new();
    let mut comparisons = 0;
    let mut reference_differences = Vec::new();
    for case in fixture["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        assert!(ids.insert(id));
        let source = case["source"].as_str().unwrap();
        let decoded_literal = case["expected_literal"].as_str().unwrap();
        // The immutable oracle records authored decoded values, before the
        // pinned foreign compiler's emission stage. These two independently
        // specified semantic values were established by source + extra probes.
        let literal = match id {
            "ascii-013" => "\n",
            "raw-multiline" => "a\nb",
            _ => decoded_literal,
        };
        assert!(!literal.is_empty());
        assert_eq!(
            case["literals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<String>(),
            decoded_literal
        );
        assert_eq!(sha256_hex(source.as_bytes()), case["source_sha256"]);
        let output = raw[id]["stdout"].as_str().unwrap();
        assert_eq!(sha256_hex(output.as_bytes()), case["stdout_sha256"]);
        assert_eq!(raw[id]["stderr"], "");
        assert_eq!(sha256_hex(b""), case["stderr_sha256"]);
        let response: serde_json::Value = serde_json::from_str(output).unwrap();
        assert_eq!(response, case["response"]);
        assert_eq!(response["version"], "1");
        assert_eq!(response["success"], true);
        assert_eq!(case["status"], 0);
        assert_eq!(response["diagnostics"], serde_json::json!([]));
        let expression = case["rust_regex"].as_str().unwrap();
        assert_eq!(response["output"], expression);
        assert_eq!(sha256_hex(expression.as_bytes()), case["rust_regex_sha256"]);
        let mut texts = std::collections::BTreeSet::from([
            String::new(),
            literal.to_owned(),
            format!("{literal}!"),
            format!("!{literal}"),
            format!("🙂{literal}\r\n"),
            format!("{literal}{literal}"),
            "\0".to_owned(),
            "unrelated".to_owned(),
        ]);
        texts.insert(decoded_literal.to_owned());
        let first = literal.chars().next().unwrap().len_utf8();
        let last = literal.char_indices().last().unwrap().0;
        texts.insert(literal[first..].to_owned());
        texts.insert(literal[..last].to_owned());
        texts.insert(format!(
            "{}{}",
            if literal.starts_with('Z') { "λ" } else { "Z" },
            &literal[first..]
        ));
        for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
            let compiled = compile(
                source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            assert_eq!(compiled.translation().profile, MATCH_PROFILE);
            let reference = regex::RegexBuilder::new(&constrained(expression, scope))
                .size_limit(1 << 20)
                .dfa_size_limit(2 << 20)
                .build()
                .unwrap();
            for text in &texts {
                let expected = model(literal, text, scope);
                let reference_span = reference.find(text).map(|m| m.range());
                if reference_span != expected {
                    reference_differences.push(format!("{id}/{scope:?} text={text:?}: reference {reference_span:?}, model {expected:?}"));
                }
                assert_eq!(compiled.find(text).unwrap(), expected, "CPU {id}/{scope:?}");
                assert_eq!(
                    compiled.is_match(text).unwrap(),
                    expected.is_some(),
                    "Boolean {id}/{scope:?}"
                );
                comparisons += 1;
            }
        }
    }
    assert!(
        reference_differences.is_empty(),
        "official/reference discrepancies: {reference_differences:#?}"
    );
    assert_eq!(ids.len(), 148);
    assert!(
        comparisons >= 4000,
        "finite matrix unexpectedly shrank: {comparisons}"
    );
}

#[test]
fn scope_oracle_is_constrained_before_matching_and_can_detect_a_wrong_wrapper() {
    // A first short alternative is not the WholeText verdict. This control
    // tests the oracle even though P0b deliberately admits no alternation yet.
    let first = regex::Regex::new("a|ab").unwrap();
    assert_eq!(first.find("ab").unwrap().range(), 0..1);
    let whole = regex::Regex::new(&constrained("a|ab", Scope::WholeText)).unwrap();
    assert_eq!(whole.find("ab").unwrap().range(), 0..2);
    let search = regex::Regex::new(&constrained("ab", Scope::Search)).unwrap();
    let at_start = regex::Regex::new(&constrained("ab", Scope::AtStart)).unwrap();
    assert!(search.is_match("xab"));
    assert!(!at_start.is_match("xab"));
    assert!(!whole.is_match("ab!"));
}

#[test]
fn supplementary_official_observations_preserve_nul_comments_and_per_literal_emission() {
    let nul_bytes = include_str!("../fixtures/p0b-nul.json");
    let emission_bytes = include_str!("../fixtures/p0b-emission.json");
    assert_eq!(
        sha256_hex(nul_bytes.as_bytes()),
        "ee4a839d80ab11899ab63e88918c308b8a854970b23ef265df46441b9fa76bcd"
    );
    assert_eq!(
        sha256_hex(emission_bytes.as_bytes()),
        "d1793b046df3db041de628eddc643d5a13e37e163041a6113cfbab84dddbe24b"
    );
    let nul: serde_json::Value = serde_json::from_str(nul_bytes).unwrap();
    let emission: serde_json::Value = serde_json::from_str(emission_bytes).unwrap();
    let raw: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/p0b-supplement-raw.json")).unwrap();
    let expected = [
        ("supplementary-cooked-nul", "\0"),
        ("bare-cr-comment", "a"),
        ("crlf-in-literal", "a\nb"),
        ("cr-lf-across-literals", "a\n\nb"),
        ("consecutive-cr-in-literal", "a\n\rb"),
    ];
    let mut observations = vec![&nul];
    observations.extend(emission["cases"].as_array().unwrap());
    assert_eq!(observations.len(), expected.len());
    assert_eq!(raw.as_object().unwrap().len(), expected.len());
    for (observation, (id, literal)) in observations.into_iter().zip(expected) {
        assert_eq!(observation["id"], id);
        let source = observation["source"].as_str().unwrap();
        assert_eq!(sha256_hex(source.as_bytes()), observation["source_sha256"]);
        let response = raw[id]["stdout"].as_str().unwrap();
        assert_eq!(
            sha256_hex(response.as_bytes()),
            observation["stdout_sha256"]
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(response).unwrap(),
            observation["response"]
        );
        assert_eq!(raw[id]["stderr"], "");
        assert_eq!(observation["status"], 0);
        let expression = observation["rust_regex"].as_str().unwrap();
        assert_eq!(
            sha256_hex(expression.as_bytes()),
            observation["rust_regex_sha256"]
        );
        for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
            let compiled = compile(
                source,
                &Options {
                    scope,
                    ..Options::default()
                },
            )
            .unwrap();
            let reference = regex::Regex::new(&constrained(expression, scope)).unwrap();
            for text in [
                literal.to_owned(),
                format!("!{literal}"),
                format!("{literal}!"),
                "a\rb".to_owned(),
                "a\r\nb".to_owned(),
                "a\n\nb".to_owned(),
                "a\n\rb".to_owned(),
                "ab".to_owned(),
                String::new(),
            ] {
                let expected = model(literal, &text, scope);
                assert_eq!(
                    reference.find(&text).map(|m| m.range()),
                    expected,
                    "reference {id}/{scope:?}"
                );
                assert_eq!(
                    compiled.find(&text).unwrap(),
                    expected,
                    "CPU {id}/{scope:?}"
                );
                assert_eq!(compiled.is_match(&text).unwrap(), expected.is_some());
            }
        }
    }
}

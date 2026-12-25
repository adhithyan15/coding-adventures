//! The upstream html5lib tokenizer suite, run against the public lexer API.
//!
//! The files in `tests/fixtures/html5lib-tests/` are byte-for-byte copies of
//! `html5lib/html5lib-tests` (see the README there for the commit and licence).
//! Each case says what an input should tokenize to, starting from one or more
//! tokenizer states. We run every (case, state) pair and compare tokens and
//! parse-error codes.
//!
//! # The ratchet
//!
//! We do not pass everything. Every failing run is named in
//! `expected-failures.txt`, and the test requires the set of failures to be
//! *exactly* that list:
//!
//! - a run that starts failing is not on the list, so the test fails;
//! - a run that starts passing is still on the list, so the test fails until
//!   the line is removed.
//!
//! So the list can only shrink without a reviewed edit that visibly grows it.
//!
//! # What cannot be represented
//!
//! Some cases feed the tokenizer a lone UTF-16 surrogate. The public API takes
//! `&str`, which cannot hold one, so those runs have nothing to run; they are
//! counted and asserted rather than silently dropped.

use std::collections::{BTreeMap, BTreeSet};

use coding_adventures_html_lexer::{
    apply_html_lex_context, create_html_lexer, HtmlLexContext, HtmlLexer, HtmlTokenizerState, Token,
};
use serde_json::{json, Value};

/// Every upstream tokenizer file. `xmlViolation.test` is left out on purpose:
/// it describes the optional "coerce to an XML infoset" tweaks, which this
/// lexer does not offer.
const FILES: [(&str, &str); 13] = [
    (
        "contentModelFlags",
        include_str!("fixtures/html5lib-tests/contentModelFlags.test"),
    ),
    ("domjs", include_str!("fixtures/html5lib-tests/domjs.test")),
    (
        "entities",
        include_str!("fixtures/html5lib-tests/entities.test"),
    ),
    (
        "escapeFlag",
        include_str!("fixtures/html5lib-tests/escapeFlag.test"),
    ),
    (
        "namedEntities",
        include_str!("fixtures/html5lib-tests/namedEntities.test"),
    ),
    (
        "numericEntities",
        include_str!("fixtures/html5lib-tests/numericEntities.test"),
    ),
    (
        "pendingSpecChanges",
        include_str!("fixtures/html5lib-tests/pendingSpecChanges.test"),
    ),
    ("test1", include_str!("fixtures/html5lib-tests/test1.test")),
    ("test2", include_str!("fixtures/html5lib-tests/test2.test")),
    ("test3", include_str!("fixtures/html5lib-tests/test3.test")),
    ("test4", include_str!("fixtures/html5lib-tests/test4.test")),
    (
        "unicodeChars",
        include_str!("fixtures/html5lib-tests/unicodeChars.test"),
    ),
    (
        "unicodeCharsProblematic",
        include_str!("fixtures/html5lib-tests/unicodeCharsProblematic.test"),
    ),
];

const EXPECTED_FAILURES: &str = include_str!("fixtures/html5lib-tests/expected-failures.txt");

/// One (case, initial state) pair.
struct Run {
    id: String,
    state: String,
    last_start_tag: Option<String>,
    input: String,
    tokens: Vec<Value>,
    errors: Vec<String>,
}

/// Undo the suite's "doubleEscaped" layer: `\uHHHH` sequences become UTF-16
/// code units. `None` means the result is not valid Unicode (a lone
/// surrogate), which `&str` cannot carry.
fn unescape(text: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\\u") {
        units.extend(rest[..at].encode_utf16());
        let hex = rest.get(at + 2..at + 6)?;
        units.push(u16::from_str_radix(hex, 16).ok()?);
        rest = &rest[at + 6..];
    }
    units.extend(rest.encode_utf16());
    String::from_utf16(&units).ok()
}

fn unescape_value(value: &Value) -> Option<Value> {
    Some(match value {
        Value::String(text) => Value::String(unescape(text)?),
        Value::Array(items) => {
            Value::Array(items.iter().map(unescape_value).collect::<Option<_>>()?)
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| Some((unescape(key)?, unescape_value(value)?)))
                .collect::<Option<_>>()?,
        ),
        other => other.clone(),
    })
}

/// Load every run, plus the number that cannot be expressed as `&str`.
fn load_runs() -> (Vec<Run>, usize) {
    let mut runs = Vec::new();
    let mut unrepresentable = 0;
    for (file, text) in FILES {
        let parsed: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        let tests = parsed["tests"].as_array().expect("a tests array");
        for (index, test) in tests.iter().enumerate() {
            let states: Vec<String> = match test.get("initialStates") {
                Some(states) => states
                    .as_array()
                    .expect("initialStates array")
                    .iter()
                    .map(|s| s.as_str().expect("state name").to_string())
                    .collect(),
                None => vec!["Data state".to_string()],
            };
            let double = test["doubleEscaped"].as_bool().unwrap_or(false);
            let input = test["input"].as_str().expect("input");
            let output = Value::Array(test["output"].as_array().expect("output").clone());
            let decoded = if double {
                unescape(input).zip(unescape_value(&output))
            } else {
                Some((input.to_string(), output))
            };
            for state in states {
                let Some((input, output)) = decoded.clone() else {
                    unrepresentable += 1;
                    continue;
                };
                runs.push(Run {
                    id: format!("{file}#{index} [{state}]"),
                    state,
                    last_start_tag: test["lastStartTag"].as_str().map(str::to_string),
                    input,
                    tokens: output.as_array().expect("token array").clone(),
                    errors: test["errors"]
                        .as_array()
                        .map(|errors| {
                            errors
                                .iter()
                                .map(|e| e["code"].as_str().expect("code").to_string())
                                .collect()
                        })
                        .unwrap_or_default(),
                });
            }
        }
    }
    (runs, unrepresentable)
}

/// Translate our tokens into the suite's array notation. Adjacent character
/// tokens are coalesced, as the suite's README requires.
fn to_html5lib(tokens: Vec<Token>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for token in tokens {
        match token {
            Token::Text(data) => match out.last_mut() {
                Some(last) if last[0] == "Character" => {
                    let joined = format!("{}{data}", last[1].as_str().unwrap_or_default());
                    last[1] = Value::String(joined);
                }
                _ => out.push(json!(["Character", data])),
            },
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => {
                let map: BTreeMap<String, String> =
                    attributes.into_iter().map(|a| (a.name, a.value)).collect();
                if self_closing {
                    out.push(json!(["StartTag", name, map, true]));
                } else {
                    out.push(json!(["StartTag", name, map]));
                }
            }
            Token::EndTag { name } => out.push(json!(["EndTag", name])),
            Token::Comment(data) => out.push(json!(["Comment", data])),
            Token::ProcessingInstruction { target, data } => {
                out.push(json!(["ProcessingInstruction", target, data]))
            }
            Token::Doctype {
                name,
                public_identifier,
                system_identifier,
                force_quirks,
            } => out.push(json!([
                "DOCTYPE",
                name,
                public_identifier,
                system_identifier,
                !force_quirks
            ])),
            Token::Eof => {}
        }
    }
    out
}

/// Run one case. `Err` carries a short description of the first difference.
fn execute(lexer: &mut HtmlLexer, run: &Run) -> Result<(), String> {
    let state = HtmlTokenizerState::from_html5lib_state(&run.state)
        .ok_or_else(|| format!("unknown state {}", run.state))?;
    let mut context = HtmlLexContext::new(state);
    context.last_start_tag = run.last_start_tag.clone();
    lexer.reset();
    apply_html_lex_context(lexer, &context).map_err(|e| e.to_string())?;
    lexer.push(&run.input).map_err(|e| format!("push: {e}"))?;
    lexer.finish().map_err(|e| format!("finish: {e}"))?;
    let tokens = to_html5lib(lexer.drain_tokens());
    if tokens != run.tokens {
        return Err(format!("tokens {} != {}", json!(tokens), json!(run.tokens)));
    }
    let errors: Vec<&str> = lexer
        .diagnostics()
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    if errors != run.errors {
        return Err(format!("errors {errors:?} != {:?}", run.errors));
    }
    Ok(())
}

#[test]
fn html5lib_tokenizer_suite_matches_the_expected_failure_list() {
    let (runs, unrepresentable) = load_runs();
    assert!(runs.len() > 6_900, "only {} runs loaded", runs.len());
    assert_eq!(unrepresentable, 4, "lone-surrogate runs");

    let expected: BTreeSet<&str> = EXPECTED_FAILURES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    // Building the machine dominates the cost, so one lexer is reset and reused.
    let mut lexer = create_html_lexer().expect("lexer builds");
    let mut actual = BTreeMap::new();
    for run in &runs {
        if let Err(why) = execute(&mut lexer, run) {
            actual.insert(run.id.clone(), (why, run.input.clone()));
        }
    }
    let new: Vec<String> = actual
        .iter()
        .filter(|(id, _)| !expected.contains(id.as_str()))
        .map(|(id, (why, input))| format!("{id}\t{input:?}\t{why}"))
        .collect();
    let fixed: Vec<&&str> = expected
        .iter()
        .filter(|id| !actual.contains_key(**id))
        .collect();
    assert!(
        new.is_empty() && fixed.is_empty(),
        "{} runs, {} failing.\nNEW failures ({}):\n{}\nNOW PASSING, remove from the list ({}): {fixed:#?}",
        runs.len(),
        actual.len(),
        new.len(),
        new.join("\n"),
        fixed.len(),
    );
}

/// Negative control: the comparison must reject a wrong expectation, both in
/// tokens and in error codes. Without this, a harness that compared nothing
/// would report a perfect score.
#[test]
fn the_oracle_rejects_wrong_tokens_and_wrong_errors() {
    let mut run = Run {
        id: "control".into(),
        state: "Data state".into(),
        last_start_tag: None,
        input: "<b>x".into(),
        tokens: vec![json!(["StartTag", "b", {}]), json!(["Character", "x"])],
        errors: Vec::new(),
    };
    let mut lexer = create_html_lexer().expect("lexer builds");
    assert_eq!(execute(&mut lexer, &run), Ok(()));
    run.errors = vec!["eof-in-tag".into()];
    assert!(execute(&mut lexer, &run).unwrap_err().starts_with("errors"));
    run.errors.clear();
    run.tokens.pop();
    assert!(execute(&mut lexer, &run).unwrap_err().starts_with("tokens"));
}

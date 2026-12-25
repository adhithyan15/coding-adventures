//! One test per README or doc-comment claim that no other test pinned down
//! exactly (BR04 §4.1). The broad behaviour is covered by the generated WHATWG
//! suites; these are the edges where "it mostly works" and "the claim is true"
//! come apart.

use std::collections::BTreeSet;

use coding_adventures_html_lexer::{
    create_html_lexer_with_context, html1_definition, lex_html, lex_html_fragment, HtmlLexContext,
    HtmlScriptingMode, HtmlTokenizerState, Token, HTML_COMMENT_TOKENIZER_STATES,
    HTML_DOCTYPE_TOKENIZER_STATES, HTML_END_TAG_TOKENIZER_STATES, HTML_FRAGMENT_TOKENIZER_STATES,
    HTML_SCRIPT_TOKENIZER_STATES, HTML_START_TAG_TOKENIZER_STATES, HTML_TEXT_MODE_TOKENIZER_STATES,
    HTML_TOKENIZER_STATES,
};
use serde_json::Value;

fn lex(context: &HtmlLexContext, source: &str) -> (Vec<Token>, Vec<String>) {
    let mut lexer = create_html_lexer_with_context(context).unwrap();
    lexer.push(source).unwrap();
    lexer.finish().unwrap();
    let codes = lexer.diagnostics().iter().map(|d| d.code.clone()).collect();
    (lexer.drain_tokens(), codes)
}

fn text(data: &str) -> Vec<Token> {
    vec![Token::Text(data.into()), Token::Eof]
}

/// README: "missing-semicolon recovery is now constrained to WHATWG's legacy
/// no-semicolon aliases". The table lists those aliases as names without `;`.
/// Every other name must stay literal without its semicolon, unless a shorter
/// legacy name is a prefix of it (`&notin` recovers through `&not`).
#[test]
fn only_legacy_names_decode_without_a_semicolon() {
    let table: Value = serde_json::from_str(include_str!("fixtures/whatwg-entities.json")).unwrap();
    let entities = table["entities"].as_array().unwrap();
    let legacy: BTreeSet<&str> = entities
        .iter()
        .filter(|e| e["semicolon"] == Value::Bool(false))
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(legacy.len(), 106, "the WHATWG legacy set");

    let mut checked = 0;
    for entity in entities {
        let name = entity["name"].as_str().unwrap().trim_end_matches(';');
        if legacy.iter().any(|alias| name.starts_with(alias)) {
            continue;
        }
        let source = format!("{name} ");
        let (tokens, _) = lex(&HtmlLexContext::data(), &source);
        assert_eq!(tokens, text(&source), "{name} must stay literal");
        checked += 1;
    }
    assert!(checked > 1_800, "only {checked} names checked");
}

/// README: "`&notin` recover[s] through the shorter legacy `&not` prefix in
/// text" and `&copycat` is literal in an attribute value.
#[test]
fn legacy_prefix_recovery_differs_between_text_and_attributes() {
    assert_eq!(lex_html("&notin").unwrap(), text("\u{ac}in"));
    assert_eq!(lex_html("&copycat").unwrap(), text("\u{a9}cat"));
    assert_eq!(lex_html("&trade").unwrap(), text("&trade"));
    let tokens = lex_html("<a b=&copycat c=&copy= d=&copy!>").unwrap();
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("{tokens:?}")
    };
    let values: Vec<&str> = attributes.iter().map(|a| a.value.as_str()).collect();
    assert_eq!(values, ["&copycat", "&copy=", "\u{a9}!"]);
}

/// README: a raw NULL becomes U+FFFD in RCDATA, RAWTEXT, PLAINTEXT, script
/// data and attribute values, and is passed through unchanged (still reported)
/// in the data state, as WHATWG requires.
#[test]
fn null_is_replaced_in_text_modes_and_preserved_in_data() {
    let null_error = ["unexpected-null-character"];
    let (tokens, codes) = lex(&HtmlLexContext::data(), "a\0b");
    assert_eq!(tokens, text("a\0b"));
    assert_eq!(codes, null_error);
    for element in ["title", "style", "script", "plaintext"] {
        let context = HtmlLexContext::for_element_text(element).unwrap();
        let (tokens, codes) = lex(&context, "a\0b");
        assert_eq!(tokens, text("a\u{fffd}b"), "{element}");
        assert_eq!(codes, null_error, "{element}");
    }
    let (tokens, _) = lex(&HtmlLexContext::data(), "<p a=\"\0\">");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("{tokens:?}")
    };
    assert_eq!(attributes[0].value, "\u{fffd}");
}

/// README and `for_element_text_with_scripting`: only `noscript` depends on the
/// scripting flag.
#[test]
fn scripting_mode_changes_noscript_and_nothing_else() {
    for element in [
        "title",
        "textarea",
        "iframe",
        "noembed",
        "noframes",
        "style",
        "xmp",
        "script",
        "plaintext",
        "div",
    ] {
        assert_eq!(
            HtmlLexContext::for_element_text_with_scripting(element, HtmlScriptingMode::Enabled),
            HtmlLexContext::for_element_text_with_scripting(element, HtmlScriptingMode::Disabled),
            "{element}"
        );
    }
    let on =
        HtmlLexContext::for_element_text_with_scripting("NoScript", HtmlScriptingMode::Enabled)
            .unwrap();
    assert_eq!(on.initial_state, HtmlTokenizerState::Rawtext);
    assert_eq!(
        lex_html_fragment("<img></noscript>", &on).unwrap(),
        vec![
            Token::Text("<img>".into()),
            Token::EndTag {
                name: "noscript".into()
            },
            Token::Eof
        ]
    );
    assert!(HtmlLexContext::for_element_text_with_scripting(
        "noscript",
        HtmlScriptingMode::Disabled
    )
    .is_none());
}

/// README: the public state lists. Each parser-facing state names a real
/// machine state, round-trips through both label forms, and every sub-list is a
/// duplicate-free part of the whole.
#[test]
fn the_published_state_lists_are_consistent() {
    let machine: BTreeSet<String> = html1_definition()
        .states
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let all: BTreeSet<&str> = HTML_TOKENIZER_STATES
        .iter()
        .map(|s| s.as_machine_state())
        .collect();
    assert_eq!(all.len(), HTML_TOKENIZER_STATES.len());
    for state in HTML_TOKENIZER_STATES {
        assert!(machine.contains(state.as_machine_state()), "{state:?}");
        assert_eq!(
            HtmlTokenizerState::from_machine_state(state.as_machine_state()),
            Some(state)
        );
        assert_eq!(
            HtmlTokenizerState::from_html5lib_state(state.as_html5lib_state()),
            Some(state)
        );
        assert_eq!(
            state.is_fragment_state(),
            state != HtmlTokenizerState::Data,
            "{state:?}"
        );
    }
    assert_eq!(
        HTML_FRAGMENT_TOKENIZER_STATES.len() + 1,
        HTML_TOKENIZER_STATES.len()
    );
    for list in [
        &HTML_SCRIPT_TOKENIZER_STATES[..],
        &HTML_TEXT_MODE_TOKENIZER_STATES,
        &HTML_DOCTYPE_TOKENIZER_STATES,
        &HTML_COMMENT_TOKENIZER_STATES,
        &HTML_START_TAG_TOKENIZER_STATES,
        &HTML_END_TAG_TOKENIZER_STATES,
    ] {
        let unique: BTreeSet<&str> = list.iter().map(|s| s.as_machine_state()).collect();
        assert_eq!(unique.len(), list.len());
        assert!(unique.is_subset(&all));
    }
}

/// Raw-text switching is the *caller's* job: the lexer on its own stays in the
/// data state after `<script>`, so markup inside it is tokenized as markup.
/// A consumer that renders or filters these tokens must apply the element
/// context after each start tag (README, "Raw text is not automatic").
#[test]
fn raw_text_switching_is_the_callers_job() {
    let tokens = lex_html("<script>\"<img>\"</script>").unwrap();
    assert!(tokens
        .iter()
        .any(|t| matches!(t, Token::StartTag { name, .. } if name == "img")));

    let context = HtmlLexContext::for_element_text("script").unwrap();
    assert_eq!(
        lex_html_fragment("\"<img>\"</script>", &context).unwrap()[0],
        Token::Text("\"<img>\"".into())
    );
}

/// README and `HtmlLexContext::for_element_text`: the element-to-text-mode map.
#[test]
fn every_text_mode_element_maps_to_its_state() {
    use HtmlTokenizerState::{Plaintext, Rawtext, Rcdata, ScriptData};
    for (element, state) in [
        ("title", Rcdata),
        ("textarea", Rcdata),
        ("iframe", Rawtext),
        ("noembed", Rawtext),
        ("noframes", Rawtext),
        ("style", Rawtext),
        ("xmp", Rawtext),
        ("noscript", Rawtext),
        ("script", ScriptData),
        ("plaintext", Plaintext),
    ] {
        let context = HtmlLexContext::for_element_text(element).unwrap();
        assert_eq!(context.initial_state, state, "{element}");
        assert_eq!(context.last_start_tag.is_some(), state != Plaintext);
    }
    assert!(HtmlLexContext::for_element_text("div").is_none());
}

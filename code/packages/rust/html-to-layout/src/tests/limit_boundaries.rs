//! Every limit in `limits.rs`, at one below, at, and one above.

use super::super::values::{inline_declaration_list, number, resolve_css_value};
use super::super::*;
use crate::grid::{parse_track, parse_track_list, positive_clamped};

fn sheet(css: &str) -> HtmlAuthorStylesheet {
    HtmlAuthorStylesheet::parse(css).unwrap()
}

fn around(limit: usize) -> [(usize, bool); 3] {
    [(limit - 1, true), (limit, true), (limit + 1, false)]
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

#[test]
fn stylesheet_bytes() {
    for (bytes, accepted) in around(limits::MAX_STYLESHEET_BYTES) {
        let rule = "p{color:red;}/*";
        let css = format!("{rule}{}*/", "x".repeat(bytes - rule.len() - 2));
        assert_eq!(css.len(), bytes);
        let parsed = HtmlAuthorStylesheet::parse(&css);
        assert_eq!(parsed.is_ok(), accepted, "{bytes}");
        if let Err(error) = parsed {
            assert_eq!(
                error.message,
                "too many stylesheet bytes: the limit is 1048576"
            );
        }
    }
}

#[test]
fn style_rules() {
    for (count, accepted) in around(limits::MAX_STYLE_RULES) {
        let parsed = HtmlAuthorStylesheet::parse(&"a{b:c;}".repeat(count));
        assert_eq!(parsed.is_ok(), accepted, "{count}");
    }
}

#[test]
fn author_stylesheets_are_refused_by_the_builder_and_ignored_by_the_cascade() {
    for (count, accepted) in around(limits::MAX_AUTHOR_STYLESHEETS) {
        let built = HtmlStyleContext::with_author_stylesheets(
            mosaic_html_theme(),
            vec!["p{color:red;}"; count],
        );
        assert_eq!(built.is_ok(), accepted, "{count}");

        // Pushed straight into the public field, the extra sheet is not read.
        let mut context = HtmlStyleContext::new(mosaic_html_theme());
        context.author_stylesheets = vec![sheet("p{color:red;}"); count - 1];
        context.author_stylesheets.push(sheet(":root{color:blue;}"));
        let expected = if accepted {
            rgb(0, 0, 255)
        } else {
            color_black()
        };
        assert_eq!(root_computed_style(&context).color, expected, "{count}");
    }
    let bad =
        HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), ["p{color:red;}", "$"]);
    assert!(bad.is_err());
}

#[test]
fn inline_style_bytes() {
    for (bytes, accepted) in around(limits::MAX_INLINE_STYLE_BYTES) {
        let declaration = "color:red;/*";
        let style = format!(
            "{declaration}{}*/",
            "x".repeat(bytes - declaration.len() - 2)
        );
        assert_eq!(style.len(), bytes);
        let parsed = parse_inline_declarations(&style);
        assert_eq!(parsed.is_ok(), accepted, "{bytes}");
        if let Ok(declarations) = parsed {
            assert_eq!(declarations.len(), 1, "{bytes}");
        }
    }
}

#[test]
fn selector_compounds_and_parts() {
    let kept = |selector: &str| sheet(&format!("{selector}{{b:c;}}")).rules.len() == 1;
    for (count, accepted) in around(limits::MAX_SELECTOR_COMPOUNDS) {
        assert_eq!(kept(&vec!["a"; count].join(" ")), accepted, "{count}");
        assert_eq!(kept(&vec!["a"; count].join(">")), accepted, "{count}");
    }
    for (count, accepted) in around(limits::MAX_SELECTOR_PARTS) {
        assert_eq!(kept(&".a".repeat(count)), accepted, "{count}");
    }
}

#[test]
fn value_tokens() {
    for (count, accepted) in around(limits::MAX_VALUE_TOKENS) {
        let parsed = sheet(&format!("p{{color:{}; c:d;}}", "a ".repeat(count)));
        let declarations = parsed.rules[0].declarations.len();
        assert_eq!(declarations == 2, accepted, "{count}");
    }
    let properties = HashMap::from([("--a".to_string(), words("x x"))]);
    for (count, accepted) in around(limits::MAX_VALUE_TOKENS) {
        let value = [
            vec!["var(".into(), "--a".into(), ")".into()],
            vec!["y".to_string(); count - 2],
        ]
        .concat();
        let resolved = resolve_css_value(&value, &properties);
        assert_eq!(resolved.is_some(), accepted, "{count}");
    }
}

#[test]
fn var_nesting_depth() {
    // `--n0` holds a value; `--nK` refers to `--n(K-1)`.
    let mut properties = HashMap::from([("--n0".to_string(), words("x"))]);
    for level in 1..=limits::MAX_VAR_DEPTH + 1 {
        properties.insert(
            format!("--n{level}"),
            words(&format!("var( --n{} )", level - 1)),
        );
    }
    for (depth, accepted) in around(limits::MAX_VAR_DEPTH) {
        let value = words(&format!("var( --n{} )", depth - 1));
        let resolved = resolve_css_value(&value, &properties);
        assert_eq!(resolved, accepted.then(|| words("x")), "{depth}");
    }
}

#[test]
fn var_substitution_count_stops_exponential_expansion() {
    let properties = HashMap::from([("--e".to_string(), Vec::new())]);
    for (count, accepted) in around(limits::MAX_VAR_SUBSTITUTIONS) {
        let value = words(&"var( --e ) ".repeat(count));
        assert_eq!(resolve_css_value(&value, &properties).is_some(), accepted);
    }
    // Each level doubles: 2^16 references from 16 short properties.
    let mut bomb = HashMap::from([("--b0".to_string(), words("x"))]);
    for level in 1..16 {
        let previous = format!("var( --b{} ) ", level - 1);
        bomb.insert(format!("--b{level}"), words(&previous.repeat(2)));
    }
    assert_eq!(resolve_css_value(&words("var( --b15 )"), &bomb), None);
}

#[test]
fn var_syntax() {
    let properties = HashMap::from([
        ("--a".to_string(), words("1px")),
        ("--loop".to_string(), words("var( --loop )")),
    ]);
    let resolve =
        |value: &str| resolve_css_value(&words(value), &properties).map(|tokens| tokens.join(" "));
    assert_eq!(resolve("a var( --a ) b"), Some("a 1px b".into()));
    assert_eq!(resolve("VAR( --a )"), Some("1px".into()));
    assert_eq!(resolve("var( --no , 2px )"), Some("2px".into()));
    assert_eq!(resolve("var( --no , )"), Some(String::new()));
    assert_eq!(
        resolve("var( --no , var( --a ) , rgb( 1 ) )"),
        Some("1px , rgb( 1 )".into())
    );
    assert_eq!(resolve("var( --loop , 3px )"), Some("3px".into()));
    for invalid in [
        "var( --no )",
        "var( --loop )",
        "var( )",
        "var( a )",
        "var( --a b )",
        "var( --a",
        "var( --no , var( --no ) )",
    ] {
        assert_eq!(resolve(invalid), None, "{invalid}");
    }
}

#[test]
fn grid_tracks() {
    let limit = limits::MAX_GRID_TRACKS;
    let length = |source: String| parse_track_list(&source).unwrap().len();
    for count in [limit - 1, limit, limit + 1] {
        let expected = count.min(limit);
        assert_eq!(length(format!("repeat({count}, 1px)")), expected);
        assert_eq!(length("1px ".repeat(count)), expected);
        assert_eq!(
            length(format!("1px repeat({count}, 1px)")),
            limit.min(count + 1)
        );
        assert_eq!(
            length(format!("repeat({count}, 1px) 1px")),
            limit.min(count + 1)
        );
        assert_eq!(
            length(format!("repeat(2, {})", "1px ".repeat(count))),
            limit
        );
    }
    assert_eq!(parse_track_list(""), None);
    assert_eq!(
        parse_track("minmax(1px, 2fr)"),
        GridTrack::parse("minmax(1px, 2fr)").ok()
    );
    assert_eq!(parse_track("min-content"), Some(GridTrack::MinContent));
    for (value, clamped) in [(limit - 1, limit - 1), (limit, limit), (limit + 1, limit)] {
        assert_eq!(positive_clamped(&value.to_string(), limit), Some(clamped));
    }
    for invalid in ["", "0", "-1", "+1", "1.5", "x"] {
        assert_eq!(positive_clamped(invalid, limit), None, "{invalid}");
    }
}

#[test]
fn lengths_and_font_sizes() {
    let max = limits::MAX_LENGTH;
    for (written, computed) in [(max - 1.0, max - 1.0), (max, max), (max + 1.0, max)] {
        let value = vec![format!("{written}px")];
        assert_eq!(parse_css_length(&value), Some(computed));
        assert_eq!(
            parse_css_length_in_context(&value, 1.0, 1.0, 1.0),
            Some(computed)
        );
    }
    for invalid in ["infpx", "nanpx", "-1px", "1", "px"] {
        assert_eq!(parse_css_length(&words(invalid)), None, "{invalid}");
    }
    assert_eq!(number("1.5"), Some(1.5));
    for invalid in ["inf", "infinity", "-inf", "NaN", "1e999", ""] {
        assert_eq!(number(invalid), None, "{invalid}");
    }
}

#[test]
fn inline_declaration_splitting() {
    for (source, list) in [
        ("a:b", "a:b;"),
        ("a:b;;c:d;", "a:b;c:d;"),
        (" ; ", ""),
        ("a:\";{}\";c:d", "a:\";{}\";c:d;"),
        ("a:'\\';';c:d", "a:'\\';';c:d;"),
        ("a:\\;x;c:d", "a:\\;x;c:d;"),
        ("a:f(;);c:d", "a:f(;);c:d;"),
        ("a:b /* ; } */;c:d", "a:b /* ; } */;c:d;"),
        ("a/**/:b", "a/**/:b;"),
        ("a:1/2", "a:1/2;"),
        ("a:b}x;c:d", "c:d;"),
        ("a:{b;c:d", "c:d;"),
        ("a:b);c:d", "c:d;"),
        ("a:[);c:d", "a:[);c:d;"),
        ("c:d;a:(b", "c:d;"),
        ("c:d;a:\"b", "c:d;"),
        ("a:\"b\nx;c:d", "c:d;"),
        ("c:d;a:b /* open", "c:d;"),
        ("c:d; /* note */", "c:d;"),
        ("c:d; /* note */ ; e:f", "c:d; e:f;"),
    ] {
        assert_eq!(inline_declaration_list(source), list, "{source:?}");
    }
}

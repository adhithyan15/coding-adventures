//! Written class items share one admission counter, including initial Rust
//! literals. The closing bracket itself consumes no item allowance.
use safex_regex::{compile, Code, Options};

#[test]
fn one_written_item_fits_exactly() {
    let mut options = Options::rust();
    options.front.max_class_items = 1;
    for (pattern, text) in [
        ("[a]", "a"),
        ("[a-z]", "z"),
        (r"[\d]", "3"),
        ("[-]", "-"),
        ("[]]", "]"),
        ("[^a]", "b"),
    ] {
        let re = compile(pattern, &options).unwrap_or_else(|e| panic!("{pattern}: {e:?}"));
        assert!(re.is_match(text).unwrap());
    }
}

#[test]
fn leading_literals_share_the_same_boundary_as_ordinary_items() {
    for pattern in ["[ab]", "[-a]", "[--]", "[]a]"] {
        let mut options = Options::rust();
        options.front.max_class_items = 1;
        let error = compile(pattern, &options).expect_err("two written items exceed one");
        assert_eq!(error.diagnostics[0].code, Code::ParseLimit, "{pattern}");
        let span = &error.diagnostics[0].span;
        assert!(span.end <= pattern.len() && pattern.is_char_boundary(span.end));
        options.front.max_class_items = 2;
        assert!(compile(pattern, &options).is_ok(), "{pattern}");
    }
}

#[test]
fn an_empty_ecmascript_class_uses_no_items() {
    let mut options = Options::ecmascript("u");
    options.front.max_class_items = 0;
    // Empty positive classes retain their existing typed semantic refusal;
    // zero written items must not turn that into a parse-budget error.
    assert_eq!(
        compile("[]", &options).unwrap_err().diagnostics[0].code,
        Code::EmptyClass
    );
    assert!(compile("[^]", &options).unwrap().is_match("a").unwrap());
    assert_eq!(
        compile("[a]", &options).unwrap_err().diagnostics[0].code,
        Code::ParseLimit
    );
}

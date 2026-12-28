//! The depth limit around the elements whose contents are inert or disabled.
//! Each case pushes such a holder to just below, at and past the limit, and
//! asks that nothing held becomes live and that what is parsed is a prefix of
//! the page (see `truncation/mod.rs`).

mod truncation;

use coding_adventures_html_parser::{BrowserDocument, MAX_TREE_DEPTH};
use dom_core::{Document, Element, Node};
use truncation::{check, parse};

/// A small limit and the default one.
const LIMITS: [usize; 2] = [16, MAX_TREE_DEPTH];

/// `source(n)` for `n` from eight below each limit to eight above it, where
/// `n` counts the wrappers outside the case. No control named `secret*` may
/// ever be live.
fn sweep(source: impl Fn(usize) -> String) {
    for limit in LIMITS {
        for n in limit - 8..=limit + 8 {
            let source = source(n);
            let found = check(&source, limit);
            assert!(
                !found.live.iter().any(|name| name.starts_with("secret")),
                "limit {limit} n {n}: {source}"
            );
            assert!(
                !found.words.iter().any(|word| word.contains("secret")),
                "limit {limit} n {n}: {source}"
            );
        }
    }
}

fn in_form(n: usize, body: &str) -> String {
    format!("<form>{}{body}<input name=after></form>", "<div>".repeat(n))
}

#[test]
fn a_disabled_fieldset_stays_disabled() {
    for inner in 0..4 {
        sweep(|n| {
            in_form(
                n,
                &format!(
                    "<fieldset disabled><legend><input name=legend></legend>{}\
                     <input type=hidden name=secret>{}</fieldset>",
                    "<div>".repeat(inner),
                    "</div>".repeat(inner),
                ),
            )
        });
    }
}

#[test]
fn a_datalist_keeps_what_follows_an_object_and_a_stray_end_tag() {
    sweep(|n| {
        in_form(
            n,
            "<datalist><span><object></span><div><input name=secret></datalist>",
        )
    });
    sweep(|n| {
        in_form(
            n,
            "<ul><li><datalist><span><object></span></li><li><input name=secret></datalist></ul>",
        )
    });
    sweep(|n| {
        in_form(
            n,
            "<datalist><object></div></div></datalist><input name=secret></object></datalist>",
        )
    });
}

#[test]
fn a_template_end_tag_inside_script_data_stays_data() {
    sweep(|n| {
        in_form(
            n,
            "<template><svg><foreignObject><script>'</template><input name=secret>'</script>\
             </foreignObject></svg><input name=secret2></template>",
        )
    });
}

#[test]
fn self_closing_foreign_elements_leave_text_modes_as_they_were() {
    for holder in ["template", "datalist"] {
        for foreign in ["<svg/>", "<math/>", "<svg><g/></svg>"] {
            for element in ["script", "style"] {
                sweep(|n| {
                    in_form(
                        n,
                        &format!(
                            "<{holder}>{foreign}<{element}>'</{holder}><input name=secret>'\
                             </{element}><input name=secret2></{holder}>"
                        ),
                    )
                });
            }
        }
    }
}

#[test]
fn cdata_in_foreign_content_in_a_template_stays_data() {
    sweep(|n| {
        in_form(
            n,
            "<template><svg><![CDATA[</template><input name=secret>]]></svg>\
             <input name=secret2></template>",
        )
    });
}

#[test]
fn holders_reached_through_reopened_formatting_stay_inert() {
    for holder in ["template", "datalist"] {
        for n in 0..=16 {
            for limit in 8..=16 {
                let source = format!(
                    "<p><b><i><u><s></p>{}<{holder}><input name=secret></{holder}>\
                     <input name=after>",
                    "<div>".repeat(n)
                );
                let found = check(&source, limit);
                assert!(!found.live.contains("secret"), "{source}");
            }
        }
    }
}

#[test]
fn tags_that_insert_more_than_themselves_stay_within_the_limit() {
    for tail in [
        "<table><td>a",
        "<table><th>a",
        "<table><tr>a",
        "<table><col>",
        "</p><input name=after>",
        "</br><input name=after>",
        "<p>a</p><input name=after>",
    ] {
        for limit in 8..=16 {
            for n in 0..=16 {
                check(&format!("{}{tail}", "<div>".repeat(n)), limit);
            }
        }
    }
}

#[test]
fn a_copy_of_the_selected_option_is_cut_to_fit() {
    // The copy lands below `selectedcontent`, deeper than what it copies.
    for limit in 8..=20 {
        for n in 0..=16 {
            let source = format!(
                "{}<select><button><selectedcontent></selectedcontent></button>\
                 <option>a<span><b>b</b></span></option></select><input name=after>",
                "<div>".repeat(n)
            );
            let found = truncation::found(&parse(&source, limit));
            assert!(
                found.deepest <= limit,
                "{} > {limit}: {source}",
                found.deepest
            );
        }
    }
}

#[test]
fn a_tree_the_caller_built_past_the_limit_is_cut_in_document_order() {
    let element = |name: &str, children| {
        Node::Element(Element {
            namespace: None,
            name: name.to_string(),
            attributes: Vec::new(),
            children,
        })
    };
    // `form` is level 1 and the holder's `input` is `wrappers + 3`.
    for holder in ["template", "datalist", "div"] {
        for wrappers in MAX_TREE_DEPTH - 6..=MAX_TREE_DEPTH + 2 {
            let mut node = element(holder, vec![element("input", Vec::new())]);
            for _ in 0..wrappers {
                node = element("div", vec![node]);
            }
            let form = element("form", vec![node, element("input", Vec::new())]);
            let summary = BrowserDocument::from_document(&Document {
                children: vec![form],
            });
            let controls: usize = summary.forms.iter().map(|form| form.controls.len()).sum();
            // Past the limit, the later sibling goes with the deep element.
            // `template` contents are no form's; `datalist` ones are listed.
            let fits = wrappers + 3 <= MAX_TREE_DEPTH;
            let expected = usize::from(fits) * (1 + usize::from(holder != "template"));
            assert_eq!(controls, expected, "{holder} under {wrappers}");
        }
    }
}

#[test]
fn a_parser_that_is_fed_again_stays_ended() {
    use coding_adventures_html_lexer::Token;
    use coding_adventures_html_parser::{HtmlParseOptions, HtmlParser, HtmlParserLimits};

    let start = |name: &str| Token::StartTag {
        name: name.into(),
        attributes: Vec::new(),
        self_closing: false,
    };
    let mut parser = HtmlParser::with_options(HtmlParseOptions {
        limits: HtmlParserLimits {
            max_tree_depth: 8,
            ..HtmlParserLimits::default()
        },
        ..HtmlParseOptions::default()
    });
    let first = parser.parse_tokens(std::iter::repeat_n(start("div"), 20));
    assert!(!first.children.is_empty());
    let second = parser.parse_tokens([start("input"), Token::Text("late".into())]);
    let summary = BrowserDocument::from_document(&second);
    assert!(summary.body_text.is_empty(), "{}", summary.body_text);
    assert!(summary.forms.is_empty());
    let codes: Vec<&str> = parser
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert_eq!(codes, ["missing-doctype", "tree-depth-limit"]);
}

#[test]
fn many_unknown_elements_before_many_stray_list_end_tags() {
    let names: String = (0..40).map(|index| format!("<x-{index}>")).collect();
    sweep(|n| {
        in_form(
            n,
            &format!(
                "<datalist>{names}{}<input name=secret></datalist>",
                "</datalist>".repeat(40)
            ),
        )
    });
}

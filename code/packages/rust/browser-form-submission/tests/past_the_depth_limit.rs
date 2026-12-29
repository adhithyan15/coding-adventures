//! `<template>`, `<datalist>` and disabled `<fieldset>` contents are never
//! submitted, however deeply the page nests them: at the parser's depth limit
//! the document ends, and nothing is moved into the form.

mod common;
use common::*;

#[test]
fn inert_contents_are_not_submitted_around_the_depth_limit() {
    // `html`, `body` and `form` take three of the levels.
    let limit = coding_adventures_html_parser::MAX_TREE_DEPTH;
    for (open, close) in [
        ("<template>", "</template>"),
        ("<datalist>", "</datalist>"),
        ("<fieldset disabled><div>", "</div></fieldset>"),
    ] {
        for divs in limit - 8..=limit + 8 {
            let source = format!(
                "<form><input type=hidden name=before value=1>{}{open}\
                 <input type=hidden name=secret value=s>\
                 <input type=checkbox checked name=box>\
                 {close}<input type=hidden name=after value=2></form>",
                "<div>".repeat(divs),
            );
            // The holder's deepest control sits this far below the `div`s.
            let below = 3 + open.matches('<').count() + 1;
            let expected: &[(&str, &str)] = if divs + below <= limit {
                &[("before", "1"), ("after", "2")]
            } else {
                &[("before", "1")]
            };
            assert_eq!(
                submit(&source).entries,
                entries(expected),
                "{open} under {divs} divs"
            );
        }
    }
}

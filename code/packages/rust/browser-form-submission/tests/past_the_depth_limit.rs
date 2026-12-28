//! `<template>` and `<datalist>` contents are never submitted, however deeply
//! the page nests them: the parser's depth limit may drop them, but never
//! moves them into the form.

mod common;
use common::*;

#[test]
fn inert_contents_are_not_submitted_around_the_depth_limit() {
    // `html`, `body` and `form` take three of the levels.
    let limit = coding_adventures_html_parser::MAX_TREE_DEPTH;
    for holder in ["template", "datalist"] {
        for divs in [limit - 5, limit - 4, limit - 3, limit, limit + 8] {
            let source = format!(
                "<form><input type=hidden name=before value=1>{}<{holder}>\
                 <input type=hidden name=secret value=s>\
                 <input type=checkbox checked name=box>\
                 </{holder}><input type=hidden name=after value=2></form>",
                "<div>".repeat(divs),
            );
            assert_eq!(
                submit(&source).entries,
                entries(&[("before", "1"), ("after", "2")]),
                "{holder} under {divs} divs"
            );
        }
    }
}

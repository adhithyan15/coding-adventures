//! Regressions for places where planning once differed from the HTML
//! standard's form submission rules.

mod common;
use common::*;

/// "Mutate action URL": the query is *replaced* by the encoded entry list,
/// even when that list is empty. The old query goes, the `?` stays.
#[test]
fn an_empty_entry_list_still_replaces_the_action_query() {
    let navigation = submit("<form action='/search?stale=1#top'><input></form>");
    assert_eq!(navigation.url, "http://example.test/search?#top");
}

/// A hidden `_charset_` field (ASCII case-insensitive) is filled in with the
/// submission's character encoding; the same name on a visible field is not.
#[test]
fn a_hidden_charset_field_reports_the_submission_encoding() {
    let navigation = submit(
        "<form><input type=hidden name=_CharSet_ value=latin1>\
         <input name=_charset_ value=typed></form>",
    );
    assert_eq!(
        navigation.entries,
        entries(&[("_CharSet_", "UTF-8"), ("_charset_", "typed")])
    );
}

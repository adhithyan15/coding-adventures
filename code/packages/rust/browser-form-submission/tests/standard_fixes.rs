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

//! UI29 §2.5 tables the roster the compiler enforces (#23294). The table and
//! `NODE_ROSTER` are one fact written twice, so they are compared here.

use moslayout_compiler::NODE_ROSTER;

const SPEC: &str = include_str!("../../../../specs/UI29-primitive-kernel.md");

#[test]
fn the_spec_table_is_the_roster() {
    let block = SPEC
        .split_once("<!-- roster:begin -->\n")
        .and_then(|(_, rest)| rest.split_once("<!-- roster:end -->"))
        .expect("UI29 §2.5 marks its roster table")
        .0;
    let expected: Vec<String> = ["| Tag | Own props |".to_string(), "|---|---|".to_string()]
        .into_iter()
        .chain(NODE_ROSTER.iter().map(|(tag, props)| {
            let props: String = props.iter().map(|p| format!(" `{p}`")).collect();
            format!("| `{tag}` |{props} |")
        }))
        .collect();
    let written: Vec<&str> = block.lines().collect();
    assert_eq!(written, expected);
}

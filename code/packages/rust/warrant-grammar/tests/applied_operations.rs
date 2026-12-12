use std::collections::HashSet;

use coding_adventures_warrant_grammar::codegen::find_applied_operations_in_expr;
use coding_adventures_warrant_grammar::parser::{Expression, QualifiedName};

fn call<'a>(name: &'a str) -> Expression<'a> {
    Expression::Reference {
        name: QualifiedName {
            segments: vec![name],
            span: (0, 0),
        },
        widths: Vec::new(),
        args: Some(Vec::new()),
        span: (0, 0),
    }
}

#[test]
fn wide_applied_call_walk_preserves_first_occurrence_and_deduplicates() {
    let names: Vec<String> = (0..2048).map(|index| format!("op_{index:04}")).collect();
    let op_names: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut elements = Vec::with_capacity(names.len() + 4);
    elements.push(call(&names[1023]));
    elements.push(call(&names[0]));
    elements.push(call(&names[1]));
    elements.push(call(&names[1023]));
    elements.extend(names.iter().map(|name| call(name)));
    elements.extend(names.iter().step_by(2).map(|name| call(name)));

    let expression = Expression::List {
        elements,
        span: (0, 0),
    };
    let actual = find_applied_operations_in_expr(&expression, &op_names);

    let mut expected = vec![names[1023].as_str(), names[0].as_str(), names[1].as_str()];
    expected.extend(
        names
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 0 && *index != 1 && *index != 1023)
            .map(|(_, name)| name.as_str()),
    );
    assert_eq!(actual, expected);
}

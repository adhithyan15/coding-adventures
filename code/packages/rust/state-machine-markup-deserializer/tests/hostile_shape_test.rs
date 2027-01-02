//! A definition's shape is untrusted too: nesting must not reach the stack.

use state_machine_markup_deserializer::from_states_toml;

/// `name = { a = { a = ... "x" } }`, `depth` tables deep.
fn nested(depth: usize, open: &str, close: &str) -> String {
    format!(
        "name = {}\"x\"{}\n",
        open.repeat(depth),
        close.repeat(depth)
    )
}

fn error(source: &str) -> String {
    from_states_toml(source).unwrap_err().to_string()
}

#[test]
fn inline_tables_nest_at_most_eight_deep() {
    assert!(!error(&nested(8, "{ a = ", " }")).contains("nest"));
    assert!(error(&nested(9, "{ a = ", " }")).contains("nest"));
}

#[test]
fn very_deep_nesting_is_refused_without_overflowing_the_stack() {
    // One brace per line, so no line is over its limit: about 40,000 levels
    // in under 256 KiB, unclosed and closed.
    let open = format!("name = {}", "{a=\n".repeat(40_000));
    let closed = format!("{open}\"x\"{}", "}\n".repeat(40_000));
    for text in [open, closed] {
        let result = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || from_states_toml(&text).is_err())
            .unwrap()
            .join();
        assert!(result.unwrap());
    }
}

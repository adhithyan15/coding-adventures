//! CWE-770: the default HTML lexer must not keep a per-code-point trace (#23015).
//!
//! The byte-level measurement lives in `state-machine-tokenizer`; this checks
//! that the HTML constructors hand out a lexer with tracing off.

use coding_adventures_html_lexer::create_html_lexer;

#[test]
fn default_html_lexer_records_no_trace_for_a_large_input() {
    let input = "<p a=b>x</p>".repeat((1 << 20) / 12);
    let mut lexer = create_html_lexer().unwrap();

    lexer.push(&input).unwrap();
    lexer.finish().unwrap();

    assert!(lexer.trace().is_empty());
    assert_eq!(lexer.discarded_trace_entries(), 0);
}

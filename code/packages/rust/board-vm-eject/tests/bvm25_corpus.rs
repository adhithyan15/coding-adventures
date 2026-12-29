//! The checked-in corpus report is what the translator says today.
//!
//! A change to the translator, to a golden module or to a driver transcript
//! that changes the report fails here until the file is regenerated:
//!
//! ```text
//!   cargo run -p board-vm-eject --example bvm25_corpus \
//!     > ../../fixtures/board-vm/bvm25-corpus.txt
//! ```

#[path = "../corpus/report.rs"]
mod report;

/// Compiled in, so that the test reads no file while it runs.
const CHECKED_IN: &str = include_str!("../../../../fixtures/board-vm/bvm25-corpus.txt");

#[test]
fn the_checked_in_corpus_report_is_current() {
    let now = report::report(&[]);
    // A checkout may give the file either line ending.
    let checked_in = CHECKED_IN.replace("\r\n", "\n");
    for (index, (was, is)) in checked_in.lines().zip(now.lines()).enumerate() {
        assert_eq!(was, is, "line {}: regenerate the report", index + 1);
    }
    assert_eq!(checked_in, now, "regenerate the report");
}

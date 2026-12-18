//! Hostile-input tests for `csv-parser` (slice LP-5 of epic #21869).
//!
//! Contract under attack: every input yields an `Err` (only
//! `CsvError::UnclosedQuote` exists) or a well-defined result, never a panic,
//! and the tokeniser's work is linear in the input.
//!
//! Attack classes covered here:
//!
//! 1. Quote left open at EOF (plain, after escaped quotes, after a newline).
//! 2. Quote inside an unquoted field (`a"b`): kept literally; and junk after
//!    a closing quote (`"a"b`): the junk is appended literally.
//! 3. Lone CR, CRLF, LFCR, runs of CR, BOM (kept as data: the crate does not
//!    strip a UTF-8 BOM, so it becomes part of the first header name), NUL.
//! 4. 1e6 columns in one row, 1e6 rows, a 1e6-character field, a 1e6-character
//!    quoted field with 5e5 escaped quotes.
//! 5. Ragged rows: short rows padded with "", long rows truncated; duplicate
//!    header names (last value wins, as `HashMap::insert`).
//! 6. Every prefix of a small representative CSV.
//!
//! NOTE on a documented amplification: `parse_csv` pads every data row to the
//! header width, so output size is `rows * header_columns`, which can exceed
//! input size quadratically (a wide header followed by many short rows).  The
//! tests therefore use `parse_records` (raw grid, no padding) for the
//! 1e6-column and 1e6-row inputs and a modest square for the padded case.
//! No limit is imposed; callers with untrusted input who need a bound should
//! use `parse_records` and cap the width themselves.
//!
//! Linear scaling is checked without asserting wall-clock bounds: each
//! operation is timed at size n and 8n (best of five) and the ratio must stay
//! below 32 (linear predicts 8, quadratic predicts 64).

use coding_adventures_csv_parser::{parse_csv, parse_csv_with_delimiter, parse_records, CsvError};
use std::time::Instant;

fn best_of_5(mut f: impl FnMut()) -> u128 {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_nanos().max(1)
        })
        .min()
        .unwrap()
}

fn assert_linear(n: usize, work: impl Fn(usize)) {
    let small = best_of_5(|| work(n));
    let large = best_of_5(|| work(8 * n));
    assert!(
        large < small * 32,
        "super-linear scaling: n={n} took {small}ns, 8n took {large}ns"
    );
}

#[test]
fn unclosed_quote_at_eof() {
    for src in [
        "\"",
        "a\n\"",
        "a,b\n1,\"x",
        "a\n\"x\"\"",
        "a\n\"x\"\"\n\n",
        "\"\"\"",
        "a\n\"line1\nline2",
    ] {
        assert_eq!(parse_csv(src), Err(CsvError::UnclosedQuote), "{src:?}");
        assert_eq!(parse_records(src, ','), Err(CsvError::UnclosedQuote));
    }
    let big = format!("a\n\"{}", "x".repeat(1_000_000));
    assert_eq!(parse_csv(&big), Err(CsvError::UnclosedQuote));
    // Properly closed variants are fine.
    assert_eq!(
        parse_records("\"\"", ',').unwrap(),
        vec![vec![String::new()]]
    );
    assert_eq!(
        parse_records("\"\"\"\"", ',').unwrap(),
        vec![vec!["\"".to_string()]]
    );
}

#[test]
fn quote_inside_unquoted_field_and_after_close() {
    let r = parse_records("a\"b,c\"d\n", ',').unwrap();
    assert_eq!(r, vec![vec!["a\"b".to_string(), "c\"d".to_string()]]);
    // Junk after a closing quote is appended literally (lenient).
    let r = parse_records("\"a\"b,\"c\"\"d\"e\n", ',').unwrap();
    assert_eq!(r, vec![vec!["ab".to_string(), "c\"de".to_string()]]);
    // A quote in an unquoted field never opens a quoted section, so the
    // newline after it still ends the record.
    let r = parse_records("a\"b\nc,d", ',').unwrap();
    assert_eq!(r.len(), 2);
}

#[test]
fn line_endings_bom_and_nul() {
    assert_eq!(parse_records("a\rb\rc", ',').unwrap().len(), 3);
    assert_eq!(parse_records("a\r\nb\r\n", ',').unwrap().len(), 2);
    // LF then CR counts as two terminators: a blank record in between.
    assert_eq!(parse_records("a\n\rb", ',').unwrap().len(), 3);
    // Run of CRs: each is a terminator (CRLF consumed as a pair).
    let n = parse_records(&"\r".repeat(100_000), ',').unwrap().len();
    assert_eq!(n, 100_000);
    let n = parse_records(&"\r\n".repeat(100_000), ',').unwrap().len();
    assert_eq!(n, 100_000);
    // BOM is not stripped: it becomes part of the first header name.
    let rows = parse_csv("\u{FEFF}a,b\n1,2\n").unwrap();
    assert_eq!(rows[0].get("\u{FEFF}a").map(String::as_str), Some("1"));
    assert!(!rows[0].contains_key("a"));
    // NUL is ordinary data, in quoted and unquoted fields.
    let rows = parse_csv("a,b\n\0,\"\0\0\"\n").unwrap();
    assert_eq!(rows[0]["a"], "\0");
    assert_eq!(rows[0]["b"], "\0\0");
    // NUL or quote as the delimiter does not panic.
    let _ = parse_csv_with_delimiter("a\0b\n1\x002", '\0');
    let _ = parse_csv_with_delimiter("a\"b\n1\"2", '"');
    let _ = parse_csv_with_delimiter("a\nb\n", '\n');
    let _ = parse_csv_with_delimiter("a\rb\r", '\r');
    // Multi-byte delimiter and data.
    let r = parse_records("\u{20AC}\u{1F600}\u{20AC}", '\u{20AC}').unwrap();
    assert_eq!(
        r,
        vec![vec![String::new(), "\u{1F600}".to_string(), String::new()]]
    );
}

#[test]
fn million_columns_in_one_row() {
    let row = ",".repeat(999_999);
    let r = parse_records(&row, ',').unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].len(), 1_000_000);
    let row = vec!["x"; 1_000_000].join(",");
    let r = parse_records(&row, ',').unwrap();
    assert_eq!(r[0].len(), 1_000_000);
    // Header-only with a million columns: no data rows, no padding work.
    assert_eq!(parse_csv(&format!("{row}\n")).unwrap().len(), 0);
}

#[test]
fn million_rows() {
    let src = "x\n".repeat(1_000_000);
    assert_eq!(parse_records(&src, ',').unwrap().len(), 1_000_000);
    let src = format!("h\n{}", "1\n".repeat(1_000_000));
    let rows = parse_csv(&src).unwrap();
    assert_eq!(rows.len(), 1_000_000);
    assert_eq!(rows[999_999]["h"], "1");
}

#[test]
fn huge_fields() {
    let f = "y".repeat(1_000_000);
    assert_eq!(parse_records(&f, ',').unwrap()[0][0].len(), 1_000_000);
    let q = format!("\"{}\"", "\"\"".repeat(500_000));
    let r = parse_records(&q, ',').unwrap();
    assert_eq!(r[0][0].len(), 500_000);
    let q = format!("\"{}\"", "a\nb,".repeat(250_000));
    assert_eq!(parse_records(&q, ',').unwrap().len(), 1);
}

#[test]
fn scaling_is_linear() {
    assert_linear(20_000, |n| {
        parse_records(&vec!["f"; n].join(","), ',').unwrap();
    });
    assert_linear(20_000, |n| {
        parse_records(&"ab,\"c\"\"d\"\r\n".repeat(n), ',').unwrap();
    });
    assert_linear(20_000, |n| {
        let _ = parse_records(&format!("\"{}", "\"\"x".repeat(n)), ',');
    });
    // Padded path with a fixed small header: cost is rows * 4.
    assert_linear(20_000, |n| {
        parse_csv(&format!("a,b,c,d\n{}", "1\n".repeat(n))).unwrap();
    });
}

#[test]
fn ragged_rows_are_padded_and_truncated() {
    let rows = parse_csv("a,b,c\n1\n1,2,3,4,5\n\n,,\n").unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["a"], "1");
    assert_eq!(rows[0]["b"], "");
    assert_eq!(rows[0]["c"], "");
    assert_eq!(rows[1]["c"], "3");
    assert_eq!(rows[1].len(), 3);
    // Blank line: an empty record padded to header width.
    assert!(rows[2].values().all(String::is_empty));
    // Duplicate header names: last column wins, map has fewer keys.
    let rows = parse_csv("a,a\n1,2\n").unwrap();
    assert_eq!(rows[0].len(), 1);
    assert_eq!(rows[0]["a"], "2");
    // Data rows far wider than the header are truncated, not an error.
    let wide = format!("h\n{}\n", vec!["x"; 100_000].join(","));
    assert_eq!(parse_csv(&wide).unwrap()[0].len(), 1);
    // Modest "wide header x many short rows" square: 2000 x 2000 cells.
    let src = format!("{}\n{}", vec!["c"; 2_000].join(","), "1\n".repeat(2_000));
    let rows = parse_csv(&src).unwrap();
    assert_eq!(rows.len(), 2_000);
}

#[test]
fn every_prefix_of_representative_csv_is_safe() {
    let src =
        "\u{FEFF}id,name,note\r\n1,\"Smith, J\",\"say \"\"hi\"\"\"\n2,\u{20AC},a\"b\rx\0y,z\n\n";
    for (end, _) in src.char_indices().chain(std::iter::once((src.len(), ' '))) {
        let p = &src[..end];
        let _ = parse_csv(p);
        let _ = parse_records(p, ',');
        let _ = parse_csv_with_delimiter(p, '\t');
    }
}

#[test]
fn trailing_delimiter_at_eof_keeps_the_empty_field() {
    // Regression (LP-5): "a,b," used to lose its final empty field while
    // "a,b,\n" kept it.
    for tail in ["", "\n", "\r\n", "\r"] {
        let r = parse_records(&format!("a,b,{tail}"), ',').unwrap();
        assert_eq!(
            r,
            vec![vec!["a".to_string(), "b".to_string(), String::new()]]
        );
    }
    assert_eq!(
        parse_records(",", ',').unwrap(),
        vec![vec![String::new(); 2]]
    );
    assert_eq!(parse_records("\"a\",", ',').unwrap()[0].len(), 2);
}

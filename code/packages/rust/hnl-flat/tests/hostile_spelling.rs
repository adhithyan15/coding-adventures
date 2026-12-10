//! Weakness class: non-canonical spellings (CWE-20 input validation,
//! CWE-1333 / parser differentials, identity confusion).
//!
//! The format promises one byte spelling per value. Every way to spell the
//! same netlist differently must be rejected, otherwise `sha256(file)` would
//! not name the design. Each test takes the valid counter file, damages
//! exactly one thing, and checks the precise error kind and line.

mod common;
use common::*;
use hnl_flat::ErrorKind::*;

#[test]
fn the_undamaged_file_is_accepted() {
    ok(COUNTER);
}

// ---- integers -----------------------------------------------------------

#[test]
fn leading_zero_in_header_count() {
    let e = expect(
        &counter_with("3 3 1 2 2 3 2", "03 3 1 2 2 3 2"),
        BadInteger,
        1,
    );
    assert_eq!(e.token, "03");
    expect(&counter_with("i clk 1", "i clk 01"), BadInteger, 2);
    expect(&counter_with("o q 2 5 6", "o q 2 05 6"), BadInteger, 5);
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 07 2 3"),
        BadInteger,
        6,
    );
    expect(&counter_with("n 5 q 0", "n 5 q 00"), BadInteger, 11);
}

#[test]
fn plus_and_minus_signs() {
    expect(&counter_with("i clk 1", "i clk +1"), BadInteger, 2);
    expect(&counter_with("i clk 1", "i clk -1"), BadInteger, 2);
    expect(&counter_with("c XOR2 5 4", "c XOR2 5 +4"), BadInteger, 8);
}

#[test]
fn eleven_digit_integer_and_ten_digit_limits() {
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 5 00000000004"),
        BadInteger,
        8,
    );
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 5 10000000000"),
        BadInteger,
        8,
    );
    // Ten digits is well-formed; the *limit* then rejects it.
    expect(
        &counter_with("3 3 1 2 2 3 2", "9999999999 3 1 2 2 3 2"),
        CountAboveLimit,
        1,
    );
    // ... and as a cell input it is simply a forward read.
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 5 9999999999"),
        ForwardRead,
        8,
    );
}

#[test]
fn non_digit_integers() {
    expect(&counter_with("i clk 1", "i clk 1x"), BadInteger, 2);
    expect(&counter_with("i clk 1", "i clk 0x1"), BadInteger, 2);
    expect(&counter_with("i clk 1", "i clk 1.0"), BadInteger, 2);
    expect(&counter_with("i clk 1", "i clk 1e0"), BadInteger, 2);
    expect(&counter_with("i clk 1", "i clk ١"), BadInteger, 2); // Arabic-Indic digit
}

// ---- version -----------------------------------------------------------

#[test]
fn version_token_other_than_one() {
    for v in ["01", "2", "0", "1.0", "+1", "1 ", "v1", "10"] {
        let bytes = counter_with("hnlf 1 ", &format!("hnlf {v} "));
        let e = err(&bytes);
        assert!(
            matches!(e.kind, BadVersion | EmptyToken | BadName),
            "version {v:?} gave {e}"
        );
        assert_eq!(e.line, 1);
    }
    expect(&counter_with("hnlf 1 ", "hnlf 01 "), BadVersion, 1);
    expect(&counter_with("hnlf 1 ", "hnlf 2 "), BadVersion, 1);
}

#[test]
fn magic_variants() {
    expect(&counter_with("hnlf", "HNLF"), BadMagic, 1);
    expect(&counter_with("hnlf", "hnl"), BadMagic, 1);
    expect(&counter_with("hnlf", "hnlfx"), BadMagic, 1);
}

// ---- whitespace --------------------------------------------------------

#[test]
fn double_space() {
    expect(&counter_with("i clk 1", "i clk  1"), EmptyToken, 2);
    expect(
        &counter_with("hnlf 1 counter2", "hnlf  1 counter2"),
        EmptyToken,
        1,
    );
    expect(&counter_with("c XOR2 5 4", "c XOR2  5 4"), EmptyToken, 8);
}

#[test]
fn leading_space() {
    expect(&counter_with("i clk 1", " i clk 1"), EmptyToken, 2);
}

#[test]
fn trailing_space() {
    expect(&counter_with("i clk 1", "i clk 1 "), TrailingToken, 2);
    expect(&counter_with("c XOR2 5 4", "c XOR2 5 4 "), TrailingToken, 8);
    expect(&counter_with("end", "end "), TrailingToken, 13);
    // Header trailing space.
    expect(
        &counter_with("3 3 1 2 2 3 2", "3 3 1 2 2 3 2 "),
        TrailingToken,
        1,
    );
}

#[test]
fn crlf_line_endings() {
    let s = String::from_utf8(COUNTER.to_vec())
        .unwrap()
        .replace('\n', "\r\n");
    let e = expect(s.as_bytes(), BadInteger, 1);
    assert_eq!(e.token, "2\\x0d");
    // Only the last line damaged.
    expect(&counter_with("end\n", "end\r\n"), UnknownLine, 13);
    // A lone CR inside a line.
    expect(&counter_with("i clk 1", "i clk\r1"), BadName, 2);
}

#[test]
fn blank_lines() {
    expect(&counter_with("i clk 1", "\ni clk 1"), EmptyToken, 2);
    expect(&counter_with("end\n", "\nend\n"), EmptyToken, 13);
    expect(b"\n", EmptyToken, 1);
}

#[test]
fn tabs() {
    expect(&counter_with("i clk 1", "i\tclk 1"), UnknownLine, 2);
    expect(&counter_with("i clk 1", "i clk\t1"), BadName, 2);
    expect(&counter_with("c XOR2 5 4", "c XOR2 5\t4"), BadInteger, 8);
}

// ---- file framing ------------------------------------------------------

#[test]
fn trailing_byte_after_end() {
    let mut b = COUNTER.to_vec();
    b.push(b'\n');
    let e = expect(&b, TrailingData, 14);
    assert_eq!(e.offset, COUNTER.len());
    let mut b = COUNTER.to_vec();
    b.extend_from_slice(b"end\n");
    expect(&b, TrailingData, 14);
    let mut b = COUNTER.to_vec();
    b.push(0);
    expect(&b, TrailingData, 14);
}

#[test]
fn missing_final_newline() {
    expect(&COUNTER[..COUNTER.len() - 1], MissingNewline, 13);
    expect(b"hnlf", MissingNewline, 1);
    expect(b"", MissingNewline, 1);
}

#[test]
fn byte_order_mark() {
    let mut b = vec![0xEF, 0xBB, 0xBF];
    b.extend_from_slice(COUNTER);
    let e = expect(&b, BadMagic, 1);
    assert_eq!(e.token, "\\xef\\xbb\\xbfhnlf");
}

#[test]
fn non_ascii_bytes() {
    expect(&counter_with("i clk 1", "i clé 1"), BadName, 2);
    expect(&counter_with("counter2", "counter\u{e9}"), BadName, 1);
    // A lone continuation byte is not even valid UTF-8.
    let mut raw = counter_with("i clk 1", "i clXk 1");
    let at = raw.iter().position(|&b| b == b'X').unwrap();
    raw[at] = 0x80;
    expect(&raw, BadName, 2);
    expect(&counter_with("i clk 1", "i\u{a0}clk 1"), UnknownLine, 2);
    expect(&counter_with("i clk 1", "i clk\u{a0}1"), BadName, 2);
    expect(&counter_with("n 5 q 0", "n 5 q 0\u{a0}"), BadInteger, 11);
}

#[test]
fn nul_and_control_bytes() {
    expect(&counter_with("i clk 1", "i cl\0k 1"), BadName, 2);
    expect(&counter_with("i clk 1", "i clk 1\u{1b}"), BadInteger, 2);
}

// ---- case and kinds ----------------------------------------------------

#[test]
fn lowercase_and_unknown_kinds() {
    expect(&counter_with("DFF_R 7 2 3", "dff_r 7 2 3"), BadKind, 6);
    expect(&counter_with("XOR2 5 4", "xor2 5 4"), BadKind, 8);
    expect(&counter_with("XOR2 5 4", "Xor2 5 4"), BadKind, 8);
    for k in [
        "CONST_0", "CONST_1", "DLATCH", "TBUF", "XOR4", "AND5", "DFF_X", "",
    ] {
        let e = err(&counter_with("XOR2 5 4", &format!("{k} 5 4")));
        assert!(matches!(e.kind, BadKind | EmptyToken), "{k}: {e}");
    }
}

#[test]
fn line_tags_are_exact() {
    expect(&counter_with("i clk 1", "I clk 1"), UnknownLine, 2);
    expect(&counter_with("n 5 q 0", "N 5 q 0"), UnknownLine, 11);
    expect(&counter_with("end\n", "END\n"), UnknownLine, 13);
    expect(&counter_with("end\n", "x\n"), UnknownLine, 13);
    // A known tag in the wrong place is a count mismatch, not a bad tag.
    expect(&counter_with("i clk 1", "o clk 1"), CountMismatch, 2);
}

// ---- names -------------------------------------------------------------

#[test]
fn name_grammar() {
    for bad in [
        "1a", "-a", "a-b", "a b", "a/b", "a:b", "a\"b", "a'b", "a\\b", "a,b", "a[0]",
    ] {
        let b = counter_with("i clk 1", &format!("i {bad} 1"));
        let e = err(&b);
        assert!(
            matches!(e.kind, BadName | TrailingToken | BadInteger),
            "{bad:?} gave {e}"
        );
    }
    expect(&counter_with("i clk 1", "i 9clk 1"), BadName, 2);
    expect(&counter_with("i clk 1", "i $clk 1"), BadName, 2);
    expect(&counter_with("i clk 1", "i .clk 1"), BadName, 2);
    // Legal: leading underscore, dots and dollars inside.
    ok(&counter_with("i clk 1", "i _c.l$k 1"));
}

#[test]
fn name_length_boundary() {
    let n256 = "a".repeat(256);
    let n257 = "a".repeat(257);
    ok(&counter_with("i clk 1", &format!("i {n256} 1")));
    ok(&counter_with("counter2", &n256));
    let e = expect(
        &counter_with("i clk 1", &format!("i {n257} 1")),
        NameTooLong,
        2,
    );
    assert!(e.token.len() <= 32);
    expect(&counter_with("counter2", &n257), NameTooLong, 1);
}

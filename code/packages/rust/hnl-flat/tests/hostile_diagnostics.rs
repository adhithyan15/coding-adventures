//! Weakness classes: log injection / unbounded diagnostics (CWE-117,
//! CWE-209, CWE-400) and determinism of the *first* error.
//!
//! The reader's error carries a line, a byte offset, a closed kind and at
//! most 32 bytes of the offending token, escaped to printable ASCII. These
//! tests feed hostile tokens and check what comes back out.

mod common;
use common::*;
use hnl_flat::{escape_token, read, ErrorKind::*, HnlfError, Limits, MAX_ECHO};

fn printable(s: &str) -> bool {
    s.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

fn assert_bounded(e: &HnlfError) {
    assert!(printable(&e.token), "unescaped output {:?}", e.token);
    // 32 input bytes escape to at most 4 characters each.
    assert!(e.token.len() <= 4 * MAX_ECHO, "{}", e.token.len());
    let shown = e.to_string();
    assert!(
        printable(&shown),
        "Display is not printable ASCII: {shown:?}"
    );
    assert!(
        shown.len() < 4 * MAX_ECHO + 80,
        "Display grew with the input"
    );
    assert!(!format!("{e:?}").contains('\n') || format!("{e:?}").len() < 400);
}

#[test]
fn echo_is_capped_at_32_bytes() {
    // A 1 MB "name".
    let huge = "a".repeat(1 << 20);
    let bytes = counter_with("i clk 1", &format!("i {huge} 1"));
    let e = rd(&bytes).unwrap_err();
    assert_eq!(e.kind, NameTooLong);
    assert_eq!(e.token, "a".repeat(32));
    assert_bounded(&e);
    // A 1 MB integer.
    let bytes = counter_with("i clk 1", &format!("i clk {}", "9".repeat(1 << 20)));
    let e = rd(&bytes).unwrap_err();
    assert_eq!(e.kind, BadInteger);
    assert_eq!(e.token.len(), 32);
    // A 1 MB unknown line tag.
    let bytes = counter_with("i clk 1", &format!("{} clk 1", "z".repeat(1 << 20)));
    let e = rd(&bytes).unwrap_err();
    assert_eq!(e.kind, UnknownLine);
    assert_eq!(e.token.len(), 32);
    // Trailing data: a megabyte after `end`.
    let mut b = COUNTER.to_vec();
    b.extend(std::iter::repeat_n(b'!', 1 << 20));
    let e = rd(&b).unwrap_err();
    assert_eq!(e.kind, TrailingData);
    assert_eq!(e.token.len(), 32);
}

#[test]
fn echo_escapes_control_and_non_ascii_bytes() {
    let mut b = counter_with("i clk 1", "i clk ~");
    let at = b.iter().position(|&c| c == b'~').unwrap();
    b.splice(at..=at, [0x1b, b'[', b'2', b'J', b'\r', 0x00, 0xff, b'\\']);
    let e = rd(&b).unwrap_err();
    assert_eq!(e.kind, BadInteger);
    assert_eq!(e.token, "\\x1b[2J\\x0d\\x00\\xff\\\\");
    assert_bounded(&e);
    // The Display text never contains a raw newline or escape byte.
    assert!(!e.to_string().contains('\n'));
    assert!(!e.to_string().contains('\u{1b}'));
}

#[test]
fn escape_token_unit() {
    assert_eq!(escape_token(b""), "");
    assert_eq!(escape_token(b"abc"), "abc");
    assert_eq!(escape_token(b"a b"), "a b");
    assert_eq!(escape_token(b"\n\t\x7f\x80"), "\\x0a\\x09\\x7f\\x80");
    assert_eq!(escape_token(b"\\"), "\\\\");
    assert_eq!(escape_token(&[b'a'; 100]), "a".repeat(32));
    // Escaping is applied to the first 32 *input* bytes.
    assert_eq!(escape_token(&[0xffu8; 100]).len(), 32 * 4);
}

#[test]
fn all_error_kinds_render_without_raw_input() {
    // Fuzz-ish: take many damaged files; every error must satisfy the bound.
    let mut rng = Rng::new(7);
    for _ in 0..2000 {
        let mut b = COUNTER.to_vec();
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(b.len() as u64) as usize;
            b[i] = rng.below(256) as u8;
        }
        if let Err(e) = rd(&b) {
            assert_bounded(&e);
            assert!(e.line >= 1);
            assert!(e.offset <= b.len());
        }
    }
}

#[test]
fn error_implements_std_error_and_display() {
    let e = rd(b"").unwrap_err();
    let _: &dyn std::error::Error = &e;
    assert!(e.to_string().contains("MissingNewline"));
    let e = rd(&counter_with("i clk 1", "i clk  1")).unwrap_err();
    assert!(e.to_string().contains("line 2"));
}

#[test]
fn byte_offsets_point_at_the_token() {
    let b = counter_with("i clk 1", "i clk 01");
    let e = rd(&b).unwrap_err();
    assert_eq!(&b[e.offset..e.offset + 2], b"01");
    let b = counter_with("c XOR2 5 4", "c XOR2 5 99");
    let e = rd(&b).unwrap_err();
    assert_eq!(
        (e.kind, &b[e.offset..e.offset + 2]),
        (ForwardRead, &b"99"[..])
    );
}

// ---- first error, in the order of the checks --------------------------

#[test]
fn the_first_error_in_file_order_is_reported() {
    // Two errors: line 2 (leading zero) and line 8 (forward read). Line 2
    // comes first.
    let b = counter_with("i clk 1", "i clk 01");
    let b = String::from_utf8(b)
        .unwrap()
        .replace("c XOR2 5 4", "c XOR2 5 9");
    assert_eq!(rd(b.as_bytes()).unwrap_err().line, 2);
    // Swap which one is earlier.
    let b = counter_with("c XOR2 5 4", "c XOR2 5 9");
    let b = String::from_utf8(b).unwrap().replace("n 6 q 1", "n 6 q 01");
    let e = rd(b.as_bytes()).unwrap_err();
    assert_eq!((e.kind, e.line), (ForwardRead, 8));
}

#[test]
fn header_checks_run_before_the_body() {
    // A header lie plus a body error: the header lie wins.
    let b = counter_with("3 3 1 2 2 3 2", "3 3 1 2 2 3 99999");
    assert_eq!(rd(&b).unwrap_err().kind, HeaderInconsistent);
    // Size check before any body line is parsed: a huge count plus a garbage
    // first body line reports the size, not the garbage.
    let b = b"hnlf 1 t 0 0 0 0 0 100000 0\n!!!\nend\n";
    assert_eq!(rd(b).unwrap_err().kind, SizeInconsistent);
    // Limits before relations before size.
    let b = b"hnlf 1 t 9 1 0 0 0 999999999 0\nend\n";
    assert_eq!(rd(b).unwrap_err().kind, CountAboveLimit);
}

#[test]
fn clock_check_comes_after_the_f_lines_and_before_the_c_lines() {
    // Output reads the clock (deferred, after `f`), and a later cell has a
    // forward read. The clock error is reported first.
    let b = counter_with("o q 2 5 6", "o q 2 5 2");
    let b = String::from_utf8(b)
        .unwrap()
        .replace("c XOR2 5 4", "c XOR2 5 9");
    assert_eq!(rd(b.as_bytes()).unwrap_err().kind, ClockUsedAsData);
    // A bad reset (deferred, after `c`) and a later bad symbol: reset first.
    let b = counter_with("f DFF_R 7 2 3", "f DFF_R 7 2 5");
    let b = String::from_utf8(b).unwrap().replace("n 6 q 1", "n 1 q 1");
    assert_eq!(rd(b.as_bytes()).unwrap_err().kind, ResetNotStateIndependent);
    // A bad symbol line precedes `end` problems.
    let b = counter_with("n 6 q 1", "n 1 q 1");
    let b = String::from_utf8(b).unwrap().replace("end\n", "end\nx\n");
    assert_eq!(rd(b.as_bytes()).unwrap_err().kind, SymbolIdRange);
}

#[test]
fn trailing_data_beats_duplicate_names() {
    // `end` ordering (6) is checked before uniqueness (7).
    let b = counter_with("i rst 1", "i clk 1");
    let mut b = b;
    b.extend_from_slice(b"junk");
    assert_eq!(rd(&b).unwrap_err().kind, TrailingData);
}

#[test]
fn port_names_are_checked_before_symbols() {
    let b = counter_with("i rst 1", "i clk 1");
    let b = String::from_utf8(b).unwrap().replace("n 6 q 1", "n 6 q 0");
    assert_eq!(rd(b.as_bytes()).unwrap_err().kind, DuplicatePortName);
}

// ---- deterministic choice among duplicates ----------------------------

/// Inputs named `names`, each width 1; no other content.
fn ports(names: &[&str]) -> Vec<u8> {
    let mut s = format!("hnlf 1 t {n} {n} 0 0 0 0 0\n", n = names.len());
    for n in names {
        s.push_str(&format!("i {n} 1\n"));
    }
    s.push_str("end\n");
    s.into_bytes()
}

#[test]
fn smallest_later_line_among_duplicate_port_names() {
    // x at lines 2 and 5; y at lines 3 and 4. Later occurrences are line 4
    // (y) and line 5 (x): the smallest is line 4, though x sorts first.
    let e = rd(&ports(&["x", "y", "y", "x"])).unwrap_err();
    assert_eq!(
        (e.kind, e.line, e.token.as_str()),
        (DuplicatePortName, 4, "y")
    );
    // Three copies: later occurrences are lines 3 and 4.
    let e = rd(&ports(&["a", "a", "a"])).unwrap_err();
    assert_eq!((e.kind, e.line), (DuplicatePortName, 3));
    // A duplicate hidden behind many distinct names.
    let mut names: Vec<String> = (0..50).map(|i| format!("n{i}")).collect();
    names.push("n7".into());
    names.push("n3".into());
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let e = rd(&ports(&refs)).unwrap_err();
    assert_eq!((e.line, e.token.as_str()), (2 + 50, "n7"));
    // The reported offset is the start of that line.
    let bytes = ports(&refs);
    assert_eq!(bytes[e.offset], b'i');
    assert!(bytes[..e.offset].ends_with(b"\n"));
    assert_eq!(
        bytes[..e.offset].iter().filter(|&&b| b == b'\n').count(),
        e.line - 1
    );
}

#[test]
fn inputs_and_outputs_share_the_duplicate_namespace_in_line_order() {
    let b = b"hnlf 1 t 1 1 2 2 0 0 0\ni a 1\no b 1 0\no a 1 1\nend\n";
    let e = rd(b).unwrap_err();
    assert_eq!(
        (e.kind, e.line, e.token.as_str()),
        (DuplicatePortName, 4, "a")
    );
    // output named like an earlier output
    let b = b"hnlf 1 t 0 0 2 2 0 0 0\no b 1 0\no b 1 1\nend\n";
    assert_eq!(rd(b).unwrap_err().line, 3);
}

/// A design with `k` flops (ids 3..) and the given (name, bit) symbols.
fn symbols(syms: &[(&str, u32)]) -> Vec<u8> {
    let k = syms.len();
    let mut s = format!("hnlf 1 t 1 1 0 0 {k} 0 {k}\ni clk 1\n");
    for _ in 0..k {
        s.push_str("f DFF 0 2\n");
    }
    for (i, (n, b)) in syms.iter().enumerate() {
        s.push_str(&format!("n {} {n} {b}\n", 3 + i));
    }
    s.push_str("end\n");
    s.into_bytes()
}

#[test]
fn smallest_later_line_among_duplicate_symbols() {
    // Lines: header 1, i 2, f 3..3+k-1, n from 3+k.
    let syms = [("x", 0), ("y", 1), ("y", 1), ("x", 0)];
    let e = rd(&symbols(&syms)).unwrap_err();
    // n lines start at line 3 + 4 = 7; the second y is the 3rd n line.
    assert_eq!(
        (e.kind, e.line, e.token.as_str()),
        (DuplicateSymbol, 9, "y")
    );
    // Same name, different bit is not a duplicate.
    ok(&symbols(&[("x", 0), ("x", 1), ("x", 2)]));
    // Same bit, different name is not a duplicate.
    ok(&symbols(&[("x", 0), ("y", 0)]));
    // Bit is compared numerically, not as text.
    ok(&symbols(&[("x", 1), ("x", 10), ("x", 100)]));
}

#[test]
fn duplicate_detection_is_independent_of_sort_stability_and_position() {
    // Reverse-sorted and sorted inputs of many distinct names plus one
    // duplicate at a known position: the answer is the later line.
    for n in [2usize, 3, 7, 64, 129, 1000] {
        for dup_at in [0usize, n / 2, n - 1] {
            let mut names: Vec<String> = (0..n).map(|i| format!("p{:05}", n - i)).collect();
            let copy = names[dup_at].clone();
            names.push(copy.clone());
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let e = read(&ports(&refs), &Limits::default()).unwrap_err();
            assert_eq!(
                (e.kind, e.line, e.token.as_str()),
                (DuplicatePortName, 2 + n, copy.as_str())
            );
        }
    }
}

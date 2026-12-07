//! Weakness classes: resource exhaustion from declared sizes (CWE-400,
//! CWE-789 memory allocation with excessive size, CWE-190 overflow,
//! CWE-1284 improper validation of a quantity).
//!
//! A header is a promise the file must keep. These tests make promises the
//! file cannot keep and assert two things: the right error, and that the
//! reader failed **before allocating** for the promise. A counting global
//! allocator (per thread, so parallel tests do not disturb each other)
//! measures every byte requested while `read` runs.

mod common;
use common::*;
use hnl_flat::{read, ErrorKind::*, Limits};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

thread_local! {
    static REQUESTED: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: forwards every call to the system allocator unchanged and only
// bumps a per-thread counter (a const-initialised `Cell`, which neither
// allocates nor needs a destructor).
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = REQUESTED.try_with(|c| c.set(c.get() + l.size() as u64));
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let _ = REQUESTED.try_with(|c| c.set(c.get() + n as u64));
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Run `f`, returning its result and the bytes requested from the allocator
/// by this thread while it ran.
fn measured<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let before = REQUESTED.with(Cell::get);
    let r = f();
    (r, REQUESTED.with(Cell::get) - before)
}

/// Assert `bytes` fails with `kind` under `limits`, fast and without a big
/// allocation.
fn lie(bytes: &[u8], limits: &Limits, kind: hnl_flat::ErrorKind) {
    let t = Instant::now();
    let (r, alloc) = measured(|| read(bytes, limits));
    let e = r.unwrap_err();
    assert_eq!(e.kind, kind, "{e}");
    assert!(
        alloc <= 2048,
        "allocated {alloc} bytes for a {}-byte file that lies about its size",
        bytes.len()
    );
    assert!(t.elapsed().as_millis() < 500);
}

const TINY_TAIL: &str = "end\n";

#[test]
fn huge_declared_counts_with_a_tiny_file_at_the_ceilings() {
    let c = Limits::CEILING;
    // Each count at its ceiling, others zero where consistent.
    for hdr in [
        "hnlf 1 t 0 0 0 0 0 4194304 0",             // 4M cells, no body
        "hnlf 1 t 0 0 0 0 1048576 0 0",             // 1M flops
        "hnlf 1 t 0 0 0 0 1048576 4194304 5242880", // everything
        "hnlf 1 t 1 1 0 0 0 0 0",                   // one input promised, none given
        "hnlf 1 t 65536 1048576 65536 1048576 1048576 4194304 5242880",
        "hnlf 1 t 1 65536 1 65536 0 0 0",
    ] {
        let bytes = format!("{hdr}\n{TINY_TAIL}");
        lie(bytes.as_bytes(), &c, SizeInconsistent);
    }
}

#[test]
fn huge_declared_counts_with_a_tiny_file_at_default_limits() {
    // Above the default limit: rejected by the limit before the size check.
    let d = Limits::default();
    lie(b"hnlf 1 t 0 0 0 0 0 4194304 0\nend\n", &d, CountAboveLimit);
    lie(b"hnlf 1 t 0 0 0 0 0 100001 0\nend\n", &d, CountAboveLimit);
    // At the default limit: passes the limit, fails the size check.
    lie(b"hnlf 1 t 0 0 0 0 0 100000 0\nend\n", &d, SizeInconsistent);
    lie(
        b"hnlf 1 t 0 0 0 0 100000 100000 200000\nend\n",
        &d,
        SizeInconsistent,
    );
}

#[test]
fn ten_digit_counts_never_overflow() {
    // Each field 9,999,999,999: far above every limit, and the sum of
    // multiples (6*PI + ... ) would overflow u32 many times over.
    let big = "9999999999";
    for field in 0..7 {
        let mut v = ["0"; 7];
        v[field] = big;
        let bytes = format!("hnlf 1 t {}\nend\n", v.join(" "));
        let e = read(bytes.as_bytes(), &Limits::CEILING).unwrap_err();
        assert!(matches!(e.kind, CountAboveLimit), "{e}");
    }
    let all = format!("hnlf 1 t {}\nend\n", [big; 7].join(" "));
    lie(all.as_bytes(), &Limits::CEILING, CountAboveLimit);
}

#[test]
fn counts_whose_sums_exceed_32_bits_but_not_their_limits() {
    // 65536 ports * 65536 width = 2^32 would wrap a u32 product. The reader
    // multiplies in u64: IB = 1,048,577 is above max_bits, and IB = 1,048,576
    // is accepted by the header and then fails the size check.
    let c = Limits::CEILING;
    lie(
        b"hnlf 1 t 65536 1048577 0 0 0 0 0\nend\n",
        &c,
        CountAboveLimit,
    );
    lie(
        b"hnlf 1 t 65536 1048576 0 0 0 0 0\nend\n",
        &c,
        SizeInconsistent,
    );
    // 65536 * 6 + 65536 * 6 + 2 * 1,048,576 + 10 * 1,048,576 + 8 * 4,194,304
    // + 8 * 5,242,880 is about 86 MB: bigger than any tiny file.
    lie(
        b"hnlf 1 t 65536 65536 65536 1048576 1048576 4194304 5242880\nend\n",
        &c,
        SizeInconsistent,
    );
}

#[test]
fn pi_greater_than_ib() {
    let d = Limits::default();
    let e = read(b"hnlf 1 t 2 1 0 0 0 0 0\nend\n", &d).unwrap_err();
    assert_eq!((e.kind, e.token.as_str()), (HeaderInconsistent, "2"));
    let e = read(b"hnlf 1 t 0 0 2 1 0 0 0\nend\n", &d).unwrap_err();
    assert_eq!((e.kind, e.token.as_str()), (HeaderInconsistent, "2"));
    // zero bits but a port promised
    lie(b"hnlf 1 t 1 0 0 0 0 0 0\nend\n", &d, HeaderInconsistent);
}

#[test]
fn ib_and_ob_above_ports_times_max_width() {
    let d = Limits::default(); // max_port_width 4096
    lie(b"hnlf 1 t 1 4097 0 0 0 0 0\nend\n", &d, HeaderInconsistent);
    lie(b"hnlf 1 t 0 0 1 4097 0 0 0\nend\n", &d, HeaderInconsistent);
    // Bits with no ports at all.
    lie(b"hnlf 1 t 0 1 0 0 0 0 0\nend\n", &d, HeaderInconsistent);
    lie(b"hnlf 1 t 0 0 0 1 0 0 0\nend\n", &d, HeaderInconsistent);
    // 4096 is fine for the header.
    let e = read(b"hnlf 1 t 1 4096 0 0 0 0 0\nend\n", &d).unwrap_err();
    assert_eq!(e.kind, SizeInconsistent);
}

#[test]
fn n_greater_than_f_plus_c() {
    let d = Limits::default();
    lie(b"hnlf 1 t 0 0 0 0 1 2 4\nend\n", &d, HeaderInconsistent);
    lie(b"hnlf 1 t 0 0 0 0 0 0 1\nend\n", &d, HeaderInconsistent);
    // N = F + C is allowed by the header (then the size check applies).
    lie(b"hnlf 1 t 0 0 0 0 1 2 3\nend\n", &d, SizeInconsistent);
}

#[test]
fn the_size_check_is_exact() {
    // Header says 1 cell and is exactly big enough for its minimum lines:
    // header + `i a 1\n` + `c BUF 0\n`(8) ... build the minimal valid file
    // and then declare one more cell.
    let ok = b"hnlf 1 t 1 1 0 0 0 1 0\ni a 1\nc BUF 2\nend\n";
    read(ok, &Limits::default()).unwrap();
    let min = b"hnlf 1 t 1 1 0 0 0 2 0\ni a 1\nc BUF 2\nend\n"; // C=2, one short
    lie(min, &Limits::default(), SizeInconsistent);
    // Exactly enough bytes for the declared minimum (but wrong content):
    // `c BUF 0\n` is 8 bytes, so the minimum is met and the error is a
    // content error, not a size error.
    let exact = b"hnlf 1 t 1 1 0 0 0 2 0\ni a 1\nc BUF 2\nXXXXXXXX\nend\n";
    let e = read(exact, &Limits::default()).unwrap_err();
    assert_eq!(e.kind, UnknownLine);
}

#[test]
fn each_line_kind_minimum_is_a_true_lower_bound() {
    // The shortest legal line of each kind must meet the table of spec 3.
    let min_lines: [(&str, usize); 6] = [
        ("i a 1\n", 6),
        ("o a 1 0\n", 8), // 6 + 2 * width(1)
        ("f DFF 0 0\n", 10),
        ("c BUF 0\n", 8),
        ("n 0 a 0\n", 8),
        ("end\n", 4),
    ];
    for (line, min) in min_lines {
        assert_eq!(line.len(), min, "{line:?}");
    }
    // And a *valid* file built only from minimal lines sits exactly on the
    // size bound: header + sum of minima == file length.
    // PI=1 PO=1 F=1 C=1 N=1; ids: 2 input, 3 flop, 4 cell.
    // `f DFF 0 2` would be 10 bytes; ids are single digit here.
    let f = "hnlf 1 t 1 1 1 1 1 1 1\ni a 1\no b 1 0\nf DFF 0 2\nc BUF 0\nn 3 a 0\nend\n";
    let n = ok(f.as_bytes());
    assert_eq!(n.symbols.len(), 1);
    let header_len = f.find('\n').unwrap() + 1;
    let need = header_len + 6 + 6 + 2 + 10 + 8 + 8 + 4;
    assert_eq!(
        need,
        f.len(),
        "the minimal file meets the bound with equality"
    );
}

#[test]
fn a_header_with_no_newline_costs_352_bytes_of_work() {
    let big = vec![b'a'; 4 << 20];
    let t = Instant::now();
    let (r, alloc) = measured(|| read(&big, &Limits::default()));
    let e = r.unwrap_err();
    assert_eq!(e.kind, HeaderTooLong);
    assert!(alloc <= 2048);
    assert!(t.elapsed().as_millis() < 500);
    assert!(e.token.len() <= 32);
    // A 352-byte line is the boundary: 351 bytes + newline at index 351 is
    // still *looked at*, and then fails the grammar rather than the length.
    let mut hdr = vec![b'a'; 351];
    hdr.push(b'\n');
    assert_eq!(read(&hdr, &Limits::default()).unwrap_err().kind, BadMagic);
    let mut hdr = vec![b'a'; 352];
    hdr.push(b'\n');
    assert_eq!(
        read(&hdr, &Limits::default()).unwrap_err().kind,
        HeaderTooLong
    );
}

#[test]
fn the_longest_legal_header_and_the_352_byte_window() {
    // OBSERVED: spec section 3 sizes the header window as 352 bytes by
    // counting *eight* 10-digit integers, but the header has seven (PI IB PO
    // OB F C N). The longest legal line is therefore 7 + 256 + 7 * 11 + 1 =
    // 341 bytes. The reader uses the spec's 352 window; lines of 342..=352
    // bytes are rejected by the grammar (an extra token), not by length.
    let name = "a".repeat(256);
    let hdr = format!("hnlf 1 {name} 9999999999 9999999999 9999999999 9999999999 9999999999 9999999999 9999999999\n");
    assert_eq!(hdr.len(), 341);
    // It parses as a header (and is then rejected by limits, not by length).
    assert_eq!(
        read(hdr.as_bytes(), &Limits::CEILING).unwrap_err().kind,
        CountAboveLimit
    );
    let longer = format!("{} 1\n", &hdr[..hdr.len() - 1]);
    assert_eq!(
        read(longer.as_bytes(), &Limits::CEILING).unwrap_err().kind,
        TrailingToken
    );
}

#[test]
fn input_larger_than_max_bytes_is_rejected_before_any_scan() {
    let big = vec![b'x'; 5 << 20];
    let (r, alloc) = measured(|| read(&big, &Limits::default()));
    assert_eq!(r.unwrap_err().kind, InputTooLarge);
    assert!(alloc <= 2048);
    // At the default limit exactly: scanned (and rejected by the grammar).
    let at = vec![b'x'; 4 << 20];
    assert_eq!(
        read(&at, &Limits::default()).unwrap_err().kind,
        HeaderTooLong
    );
}

#[test]
fn allocation_stays_proportional_to_the_input_when_the_body_lies() {
    // A header that passes the size check with the *smallest possible*
    // lines per kind, but whose body is garbage. Whatever the reader
    // allocated up front is bounded by a small multiple of the file length.
    let cases = [
        ("hnlf 1 t 0 0 0 0 0 50000 0", "c BUF 0\n", 50000usize),
        ("hnlf 1 t 0 0 0 0 20000 0 0", "f DFF 0 0\n", 20000),
        ("hnlf 1 t 5000 5000 0 0 0 0 0", "i a 1\n", 5000),
        ("hnlf 1 t 0 0 5000 5000 0 0 0", "o a 1 0\n", 5000),
        ("hnlf 1 t 0 0 0 0 20000 20000 40000", "n 0 a 0\n", 40000),
    ];
    for (hdr, line, count) in cases {
        let mut file = format!("{hdr}\n").into_bytes();
        // Enough filler lines to satisfy the size bound, all garbage.
        for _ in 0..count + 20000 {
            file.extend_from_slice(line.replace('a', "b").replace("BUF", "XXX").as_bytes());
        }
        file.extend_from_slice(b"end\n");
        let (r, alloc) = measured(|| read(&file, &Limits::default()));
        assert!(r.is_err());
        assert!(
            alloc <= 16 * file.len() as u64 + 4096,
            "{hdr}: allocated {alloc} for {} bytes",
            file.len()
        );
    }
}

#[test]
fn a_single_port_cannot_ask_for_more_than_ob_ids() {
    // Declared OB = 4 but the line claims width 4096: rejected on the width
    // *before* ids are read (and before the Vec for them is sized).
    let (r, alloc) = measured(|| {
        read(
            b"hnlf 1 t 1 4 1 4 0 0 0\ni a 4\no y 4096 2 3 4 5\nend\n",
            &Limits::default(),
        )
    });
    assert_eq!(r.unwrap_err().kind, WidthSumMismatch);
    assert!(alloc < 1024);
}

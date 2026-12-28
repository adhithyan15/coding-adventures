//! The fault plan: the memory is refused, and the allocation is counted.

use std::cell::RefCell;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_text_ingest::{
    ingest_with, Heap, IngestError, Limits, Memory, Origin, OutOfMemory, Overflow,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// A budget of bytes. It remembers what it was asked for.
struct Budget {
    bytes: usize,
    asked: RefCell<Vec<usize>>,
}

impl Budget {
    fn of(bytes: usize) -> Budget {
        Budget {
            bytes,
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Memory for Budget {
    fn grant(&self, bytes: usize) -> Result<(), OutOfMemory> {
        self.asked.borrow_mut().push(bytes);
        if bytes > self.bytes {
            return Err(OutOfMemory);
        }
        Ok(())
    }
}

/// Says yes and does nothing else: there is nothing else it could do.
struct Approves;

impl Memory for Approves {
    fn grant(&self, _bytes: usize) -> Result<(), OutOfMemory> {
        Ok(())
    }
}

/// The control for the security finding: whoever grants the memory has no say
/// in what is put in it.
#[test]
fn an_implementation_cannot_influence_the_text() {
    let limits = Limits {
        max_bytes: 4,
        max_chars: 4,
        overflow: Overflow::Truncate,
        ..Limits::default()
    };
    for raw in [&b""[..], b"ab", b"abcdefgh", "é\u{ad}é".as_bytes()] {
        let granted = ingest_with(&Approves, raw, Origin::Remote, &limits).unwrap();
        let heap = ingest_with(&Heap, raw, Origin::Remote, &limits).unwrap();
        assert_eq!(granted, heap);
        assert!(granted.as_str().len() <= 4);
    }
    assert_eq!(
        ingest_with(&Approves, b"ab", Origin::Remote, &limits)
            .unwrap()
            .as_str(),
        "ab"
    );
}

#[test]
fn a_refused_reservation_is_a_typed_error_and_nothing_is_kept() {
    let budget = Budget::of(4);
    let out = ingest_with(&budget, b"hello", Origin::User, &Limits::default());
    assert_eq!(out, Err(IngestError::OutOfMemory));
    assert_eq!(*budget.asked.borrow(), [15]);
    // The same budget serves a text that fits it.
    let out = ingest_with(&budget, b"h", Origin::User, &Limits::default()).unwrap();
    assert_eq!(out.as_str(), "h");
}

#[test]
fn the_one_request_is_never_over_the_byte_cap() {
    let limits = Limits {
        max_bytes: 10,
        overflow: Overflow::Truncate,
        ..Limits::default()
    };
    let budget = Budget::of(10);
    let big = vec![b'a'; 10_000];
    let out = ingest_with(&budget, &big, Origin::Remote, &limits).unwrap();
    assert!(out.truncated());
    assert_eq!(*budget.asked.borrow(), [10]);
}

#[test]
fn input_over_its_cap_allocates_nothing() {
    let limits = Limits {
        max_input_bytes: 100,
        ..Limits::default()
    };
    let big = vec![b'a'; 101];
    let (out, stats) = measure(|| ingest_with(&Heap, &big, Origin::Remote, &limits));
    assert_eq!(out, Err(IngestError::InputTooLong { limit: 100 }));
    assert_eq!(stats.expect("installed").allocations, 0);
}

#[test]
fn a_large_input_costs_one_allocation_of_the_cap() {
    let limits = Limits {
        max_bytes: 64,
        overflow: Overflow::Truncate,
        ..Limits::default()
    };
    // Every byte is bad UTF-8 or replaced: the worst growth there is.
    let big = vec![0xff_u8; 60_000];
    let lossy = Limits {
        utf8: mosaic_text_ingest::Utf8::Replace,
        ..limits
    };
    let (out, stats) = measure(|| ingest_with(&Heap, &big, Origin::Remote, &lossy));
    assert!(out.unwrap().truncated());
    let stats = stats.expect("installed");
    assert_eq!((stats.allocations, stats.bytes_allocated), (1, 64));
}

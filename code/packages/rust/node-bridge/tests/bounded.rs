//! # CWE suite for `node-bridge`'s conversion limits (issue #22884)
//!
//! `bounded.rs` is included by path: it has no N-API calls, so this test links
//! and runs without Node.js on every platform.  The same rules are checked
//! through a real addon in `typescript/irc-server-native`.

#[path = "../src/bounded.rs"]
mod bounded;

use bounded::*;
use std::convert::Infallible;

fn never(_: u32) -> Result<Option<u8>, Infallible> {
    panic!("no element may be read")
}

#[test]
fn cwe770_a_huge_claimed_length_is_refused_before_any_allocation_or_read() {
    for len in [MAX_JS_ARRAY_LEN + 1, u32::MAX] {
        let result = collect_bounded::<u8, _>(
            len,
            MAX_JS_ARRAY_LEN,
            |_, _| panic!("no allocation may happen"),
            never,
        );
        assert_eq!(result, Err(BoundedError::TooLong { len, max: MAX_JS_ARRAY_LEN }));
    }
}

#[test]
fn cwe770_the_initial_reservation_does_not_trust_the_claimed_length() {
    let mut asked = Vec::new();
    let out = collect_bounded::<u8, Infallible>(
        MAX_JS_ARRAY_LEN,
        MAX_JS_ARRAY_LEN,
        |v, n| {
            asked.push(n);
            try_reserve(v, n)
        },
        |_| Ok(None), // a sparse array: all holes
    )
    .unwrap();
    assert!(out.is_empty());
    assert_eq!(asked, [MAX_INITIAL_RESERVE]);
}

#[test]
fn elements_are_kept_in_order_up_to_the_cap() {
    let len = MAX_INITIAL_RESERVE as u32 * 3;
    let out = collect_bounded::<u32, Infallible>(len, len, try_reserve, |i| {
        Ok((i % 2 == 0).then_some(i))
    })
    .unwrap();
    assert_eq!(out, (0..len).step_by(2).collect::<Vec<_>>());
    assert_eq!(collect_bounded::<u8, Infallible>(0, 0, try_reserve, |_| Ok(None)), Ok(vec![]));
}

/// Fault injection: the allocator fails on the Nth request.
#[test]
fn fault_allocation_failure_is_an_error_not_an_abort() {
    for fail_on in [1, 2] {
        let mut calls = 0;
        let result = collect_bounded::<u8, Infallible>(
            MAX_INITIAL_RESERVE as u32 + 1,
            MAX_JS_ARRAY_LEN,
            |v, n| {
                calls += 1;
                if calls == fail_on {
                    return false;
                }
                v.reserve_exact(n);
                true
            },
            |_| Ok(Some(0)),
        );
        assert_eq!(result, Err(BoundedError::OutOfMemory));
    }
}

#[test]
fn fault_a_throwing_element_stops_the_conversion() {
    let result = collect_bounded(3, 3, try_reserve, |i| {
        if i == 1 {
            Err("getter threw")
        } else {
            Ok(Some(i))
        }
    });
    assert_eq!(result, Err(BoundedError::Element("getter threw")));
}

#[test]
fn cwe190_string_buffer_sizes_cannot_overflow_or_abort() {
    assert_eq!(string_buffer(0), Some(vec![0]));
    assert_eq!(string_buffer(3), Some(vec![0; 4]));
    assert_eq!(string_buffer(usize::MAX), None); // len + 1 overflows
    assert_eq!(string_buffer(usize::MAX - 1), None); // cannot be allocated
}

#[test]
fn cwe20_cwe190_numbers_are_rejected_rather_than_coerced() {
    assert_eq!(integer_in_range(0.0, 0, 65535), Some(0));
    assert_eq!(integer_in_range(65535.0, 0, 65535), Some(65535));
    for bad in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -1.0,
        0.5,
        65536.0,
        4_294_967_297.0,
    ] {
        assert_eq!(integer_in_range(bad, 0, 65535), None, "{bad}");
    }
}

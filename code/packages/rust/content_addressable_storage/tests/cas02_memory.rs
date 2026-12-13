//! MemoryBackend tests: protocol shape, no-replace rule, and buffer hygiene.
//!
//! Rust moves rather than aliases, but the backend still clones on the way
//! in and out: the caller's `&[u8]` borrows buffers the caller keeps, and
//! the returned `Vec<u8>` must never share storage with the map.

use coding_adventures_content_addressable_storage::cas02::{
    Digest, HashAlgorithm, MemoryBackend, ObjectBackend,
};

fn fnv32(data: &[u8]) -> Vec<u8> {
    let mut h: u32 = 0x811c_9dc5;
    for byte in data {
        h ^= u32::from(*byte);
        h = h.wrapping_mul(0x0100_0193);
    }
    h.to_be_bytes().to_vec()
}

fn address(bytes: &[u8]) -> Digest {
    HashAlgorithm::new("t", 4, fnv32)
        .unwrap()
        .digest(bytes)
        .unwrap()
}

#[test]
fn debug_format_leaks_no_payload() {
    let backend = MemoryBackend::new();
    let payload = b"topsecret-payload".to_vec();
    let at = address(b"secret");
    backend.put_if_absent(&at, &payload).unwrap();
    let rendered = format!("{backend:?}");
    // Exact shape: a derived `Debug` would render the map with decimal
    // bytes (`[116, ...]` for 't'), so substring absence alone would pass
    // pre-fix. The exact match fails on any payload-bearing format.
    assert_eq!(rendered, "MemoryBackend { objects: 1 }");
    assert!(
        !rendered.contains("116"),
        "no decimal payload bytes: {rendered}"
    );
}

#[test]
fn absent_reads_are_none() {
    let backend = MemoryBackend::new();
    assert_eq!(backend.read(&address(b"x")).unwrap(), None);
}

#[test]
fn put_then_read_round_trips() {
    let backend = MemoryBackend::new();
    let at = address(b"xy");
    backend.put_if_absent(&at, b"zz").unwrap();
    assert_eq!(backend.read(&at).unwrap(), Some(b"zz".to_vec()));
}

#[test]
fn insertion_never_replaces() {
    let backend = MemoryBackend::new();
    let at = address(b"xy");
    assert_eq!(backend.put_if_absent(&at, b"a").unwrap(), b"a");
    assert_eq!(backend.put_if_absent(&at, b"a").unwrap(), b"a");
}

#[test]
fn stored_bytes_survive_caller_mutation_both_ways() {
    let backend = MemoryBackend::new();
    let at = address(b"xy");
    let mut input = b"hi".to_vec();
    backend.put_if_absent(&at, &input).unwrap();
    input[0] = 0;
    assert_eq!(backend.read(&at).unwrap(), Some(b"hi".to_vec()));
    let mut out = backend.read(&at).unwrap().unwrap();
    out[0] = 0;
    assert_eq!(backend.read(&at).unwrap(), Some(b"hi".to_vec()));
}

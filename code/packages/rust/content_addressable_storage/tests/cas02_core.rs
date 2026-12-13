//! CAS02 core tests: identifiers, digests, algorithms, and the facade.
//!
//! Every validation accepts and rejects, every facade path succeeds and
//! fails typed, and equality walks each arc. The 4-byte FNV-1a test hash
//! keeps vectors tiny; production callers inject real hashes.

use coding_adventures_content_addressable_storage::cas02::{
    BackendError, Digest, Error, HashAlgorithm, MemoryBackend, MissingObject, ObjectBackend,
    ObjectTooLarge, PutError, ReadError, VerifiedCas,
};

fn fnv32(data: &[u8]) -> Vec<u8> {
    let mut h: u32 = 0x811c_9dc5;
    for byte in data {
        h ^= u32::from(*byte);
        h = h.wrapping_mul(0x0100_0193);
    }
    h.to_be_bytes().to_vec()
}

fn test32() -> HashAlgorithm {
    HashAlgorithm::new("test32", 4, fnv32).unwrap()
}

#[test]
fn digest_constructs_spells_hex_and_reports_length() {
    let digest = Digest::new("sha256", &[0, 171, 255, 16]).unwrap();
    assert_eq!(digest.algorithm(), "sha256");
    assert_eq!(digest.hex(), "00abff10");
    assert_eq!(digest.value(), &[0, 171, 255, 16]);
}

#[test]
fn digest_copies_bytes_on_construction() {
    let mut input = vec![1u8, 2, 3, 4];
    let digest = Digest::new("a1", &input).unwrap();
    input[0] = 9;
    assert_eq!(digest.hex(), "01020304");
}

#[test]
fn digest_rejects_bad_identifiers_and_lengths() {
    for bad in ["", "SHA256", "a/b", "a b", "9abc"] {
        assert!(Digest::new(bad, &[0]).is_err(), "{bad}");
    }
    let long = "a".repeat(33);
    assert!(Digest::new(&long, &[0]).is_err());
    assert!(Digest::new("a", &[]).is_err());
    assert!(Digest::new("a", &[0u8; 65]).is_err());
    assert!(Digest::new("a", &[0u8; 64]).is_ok());
    assert_eq!(Digest::new("z-9_0", &[0]).unwrap().algorithm(), "z-9_0");
}

#[test]
fn from_hex_round_trips_and_rejects_sloppy_encodings() {
    let digest = Digest::from_hex("x", "00abff10").unwrap();
    assert_eq!(digest.hex(), "00abff10");
    for bad in ["", "0", "00A", "00ABFF10", "zz", "00abff1"] {
        assert!(Digest::from_hex("x", bad).is_err(), "{bad}");
    }
    assert!(Digest::from_hex("x", &"0".repeat(130)).is_err());
}

#[test]
fn digest_equality_walks_every_arc() {
    let digest = Digest::new("a", &[1, 2]).unwrap();
    assert_eq!(digest, digest.clone());
    assert_eq!(
        digest,
        Digest::new("a", &[1, 2]).unwrap(),
        "equal digests match"
    );
    assert_ne!(Digest::new("b", &[1, 2]).unwrap(), digest);
    assert_ne!(Digest::new("a", &[1, 3]).unwrap(), digest);
    assert_ne!(Digest::new("a", &[1, 2, 3]).unwrap(), digest);
    // Same bytes hash together: usable as map keys.
    let mut map = std::collections::HashMap::new();
    map.insert(digest.clone(), 1);
    assert_eq!(map.get(&Digest::new("a", &[1, 2]).unwrap()), Some(&1));
}

#[test]
fn algorithm_rejects_bad_descriptions() {
    assert!(HashAlgorithm::new("X", 4, fnv32).is_err());
    assert!(HashAlgorithm::new("ok", 0, fnv32).is_err());
    assert!(HashAlgorithm::new("ok", 65, fnv32).is_err());
}

#[test]
fn digest_validates_provider_output() {
    fn short(_: &[u8]) -> Vec<u8> {
        vec![1]
    }
    let algorithm = test32();
    assert_eq!(algorithm.digest(b"hi").unwrap().hex().len(), 8);
    let short = HashAlgorithm::new("short", 4, short).unwrap();
    assert!(short.digest(b"x").is_err());
}

#[test]
fn validate_accepts_matches_and_rejects_mismatches() {
    let algorithm = test32();
    let good = algorithm.digest(b"g").unwrap();
    assert!(algorithm.validate(&good).is_ok());
    let other = HashAlgorithm::new("o", 4, fnv32)
        .unwrap()
        .digest(b"g")
        .unwrap();
    assert!(algorithm.validate(&other).is_err());
    let wide = HashAlgorithm::new("test32", 5, |data| {
        let mut out = fnv32(data);
        out.push(0);
        out
    })
    .unwrap()
    .digest(b"g")
    .unwrap();
    assert!(algorithm.validate(&wide).is_err());
}

#[test]
fn put_and_get_round_trip_with_identical_addresses() {
    let backend = MemoryBackend::new();
    let cas = VerifiedCas::new(backend, test32());
    let address = cas.put(b"abc").unwrap();
    assert_eq!(address, test32().digest(b"abc").unwrap());
    assert_eq!(cas.get(&address).unwrap(), b"abc");
    assert_eq!(cas.put(b"abc").unwrap(), address);
}

#[test]
fn missing_reads_carry_the_address() {
    let backend = MemoryBackend::new();
    let cas = VerifiedCas::new(backend, test32());
    let address = test32().digest(b"absent").unwrap();
    match cas.get(&address) {
        Err(Error::MissingObject(MissingObject { address: got })) => {
            assert_eq!(got, address);
        }
        other => panic!("expected MissingObject, got {other:?}"),
    }
}

#[test]
fn colliding_provider_turns_the_second_put_corrupt() {
    fn constant(_: &[u8]) -> Vec<u8> {
        vec![0, 0]
    }
    let algorithm = HashAlgorithm::new("const", 2, constant).unwrap();
    let cas = VerifiedCas::new(MemoryBackend::new(), algorithm);
    cas.put(b"one").unwrap();
    assert!(matches!(cas.put(b"two"), Err(Error::CorruptObject(_))));
}

#[derive(Debug)]
struct FixedBackend {
    bytes: Vec<u8>,
}

impl ObjectBackend for FixedBackend {
    fn read(&self, _address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(Some(self.bytes.clone()))
    }

    fn put_if_absent(&self, _address: &Digest, _data: &[u8]) -> Result<Vec<u8>, PutError> {
        Ok(self.bytes.clone())
    }
}

#[test]
fn wrong_stored_bytes_are_corrupt_never_returned() {
    let address = test32().digest(b"one").unwrap();
    let cas = VerifiedCas::new(
        FixedBackend {
            bytes: vec![2, 2, 2, 2],
        },
        test32(),
    );
    assert!(matches!(cas.get(&address), Err(Error::CorruptObject(_))));
}

#[derive(Debug)]
struct FailingBackend;

impl ObjectBackend for FailingBackend {
    fn read(&self, _address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
        Err(ReadError::Backend(BackendError::new("down")))
    }

    fn put_if_absent(&self, _address: &Digest, _data: &[u8]) -> Result<Vec<u8>, PutError> {
        Err(PutError::Backend(BackendError::new("down")))
    }
}

#[test]
fn typed_backend_failures_pass_through_unwrapped() {
    let cas = VerifiedCas::new(FailingBackend, test32());
    let address = test32().digest(b"x").unwrap();
    assert!(matches!(cas.get(&address), Err(Error::Backend(_))));
    assert!(matches!(cas.put(b"x"), Err(Error::Backend(_))));
}

#[test]
fn size_refusal_preserves_size_and_limit() {
    #[derive(Debug)]
    struct Tiny;

    impl ObjectBackend for Tiny {
        fn read(&self, _address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
            Ok(None)
        }

        fn put_if_absent(&self, _address: &Digest, data: &[u8]) -> Result<Vec<u8>, PutError> {
            Err(PutError::TooLarge(ObjectTooLarge {
                size: data.len(),
                limit: 0,
            }))
        }
    }

    let cas = VerifiedCas::new(Tiny, test32());
    match cas.put(b"xyz") {
        Err(Error::TooLarge(e)) => {
            assert_eq!((e.size, e.limit), (3, 0));
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
}

#[test]
fn wrong_algorithm_fails_before_backend_access() {
    use std::cell::Cell;

    #[derive(Debug)]
    struct Probe {
        touched: Cell<bool>,
    }

    impl ObjectBackend for Probe {
        fn read(&self, _address: &Digest) -> Result<Option<Vec<u8>>, ReadError> {
            self.touched.set(true);
            Ok(None)
        }

        fn put_if_absent(&self, _address: &Digest, data: &[u8]) -> Result<Vec<u8>, PutError> {
            self.touched.set(true);
            Ok(data.to_vec())
        }
    }

    let probe = Probe {
        touched: Cell::new(false),
    };
    let foreign = HashAlgorithm::new("nope", 4, fnv32)
        .unwrap()
        .digest(b"x")
        .unwrap();
    let cas = VerifiedCas::new(probe, test32());
    assert!(matches!(cas.get(&foreign), Err(Error::InvalidDigest(_))));
}

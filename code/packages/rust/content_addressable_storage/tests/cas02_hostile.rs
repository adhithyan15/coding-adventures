//! Hostile-input vectors for CAS02 address handling (VER S3 spirit).
//!
//! Deterministic corpus, no RNG: every malformed identifier and encoding the
//! validators must refuse closed (typed `Err`, never a panic, never an
//! accept). Complements the unit tests, which pin the happy paths.

use coding_adventures_content_addressable_storage::cas02::Digest;

#[test]
fn hostile_algorithm_names_refuse_closed() {
    let long = "a".repeat(33);
    let hostile = [
        "",
        "SHA256",
        "Sha256",
        "a/b",
        "a b",
        "a.b",
        "9abc",
        "-abc",
        "_abc",
        "a\0b",
        "a\n",
        "\nsha256",
        "sha256\n",
        "é",
        "🎉",
        long.as_str(),
    ];
    for name in hostile {
        assert!(
            Digest::new(name, &[0]).is_err(),
            "must refuse algorithm identifier {name:?}"
        );
    }
    // Boundary accepts still hold after the refusals.
    assert!(Digest::new("a", &[0]).is_ok());
    assert!(Digest::new(&"a".repeat(32), &[0]).is_ok());
    assert!(Digest::new("z-9_0", &[0]).is_ok());
}

#[test]
fn hostile_hex_encodings_refuse_closed() {
    let hostile = [
        "",
        "0",
        "00A",
        "00ABFF10",
        "zz",
        "00abff1",
        "00abff100",
        " 00ab",
        "00ab ",
        "00ab\n",
        "00ab\0",
        "éé",
        "0x00ab",
        "00ABFF10",
    ];
    for text in hostile {
        assert!(
            Digest::from_hex("x", text).is_err(),
            "must refuse hex encoding {text:?}"
        );
    }
    assert!(Digest::from_hex("x", &"0".repeat(130)).is_err());
    assert!(Digest::from_hex("x", &"ab".repeat(4096)).is_err());
    // Boundary accepts still hold after the refusals.
    assert_eq!(Digest::from_hex("x", "00").unwrap().hex(), "00");
    assert_eq!(
        Digest::from_hex("x", &"ab".repeat(64)).unwrap().hex(),
        "ab".repeat(64)
    );
}

#[test]
fn hostile_value_lengths_refuse_closed() {
    assert!(Digest::new("a", &[]).is_err());
    assert!(Digest::new("a", &vec![0u8; 65]).is_err());
    // A large-but-valid value is accepted (65 bytes is the only refusal).
    assert!(Digest::new("a", &vec![7u8; 64]).is_ok());
}

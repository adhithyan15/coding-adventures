//! `uuid` and `versioned_uuid`: RFC 9562 §4.
//! <https://www.rfc-editor.org/rfc/rfc9562#section-4>

mod support;

use support::{oracles, *};

/// The example of §4 and the test vectors of appendix A, one for each version
/// (RFC text; the values are facts, copied by hand).
const VERSIONED: &[&str] = &[
    "f81d4fae-7dec-11d0-a765-00a0c91e6bf6",
    "C232AB00-9414-11EC-B3C8-9F6BDECED846",
    "5df41881-3aed-3515-88a7-2f4a814cf09e",
    "919108f7-52d1-4320-9bac-f847db4148a8",
    "2ed6657d-e927-568b-95e1-2665a8aea6a2",
    "1EC9414C-232A-6B00-B3C8-9F6BDECED846",
    "017F22E2-79B0-7CC3-98C4-DC0C0C07398F",
    "2489E9AD-2EE2-8E00-8EC9-32D5F69181C0",
    "5c146b14-3c52-8afd-938a-375d0df1fbf6",
];
/// §5.9, §5.10, and values with no version or variant of this RFC.
const UNVERSIONED: &[&str] = &[
    "00000000-0000-0000-0000-000000000000",
    "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF",
    "f81d4fae-7dec-01d0-a765-00a0c91e6bf6",
    "f81d4fae-7dec-91d0-a765-00a0c91e6bf6",
    "f81d4fae-7dec-11d0-7765-00a0c91e6bf6",
    "f81d4fae-7dec-11d0-c765-00a0c91e6bf6",
];
const NOT_UUIDS: &[&str] = &[
    "",
    "f81d4fae-7dec-11d0-a765-00a0c91e6bf",
    "f81d4fae-7dec-11d0-a765-00a0c91e6bf66",
    "f81d4fae-7dec-11d0-a765-00a0c91e6bfg",
    "f81d4fae7dec11d0a76500a0c91e6bf6",
    "f81d4fae-7dec-11d0-a76500a0c91e6bf6",
    "f81d4fa-e7dec-11d0-a765-00a0c91e6bf6",
    "{f81d4fae-7dec-11d0-a765-00a0c91e6bf6}",
    "urn:uuid:f81d4fae-7dec-11d0-a765-00a0c91e6bf6",
    "f81d4fae-7dec-11d0-a765-00a0c91e6bf6\n",
    " f81d4fae-7dec-11d0-a765-00a0c91e6bf6",
    "f81d4fae_7dec_11d0_a765_00a0c91e6bf6",
    "f81d4fae\u{2010}7dec-11d0-a765-00a0c91e6bf6",
    "ｆ81d4fae-7dec-11d0-a765-00a0c91e6bf6",
];
const PIECES: &[&str] = &["0", "1", "7", "8", "9", "a", "F", "g", "-", "-", " ", "é"];

fn seeds() -> Vec<&'static str> {
    [VERSIONED, UNVERSIONED].concat()
}

#[test]
fn conformance() {
    let all = seeds();
    vectors("uuid", oracles::uuid, &all, NOT_UUIDS);
    let not = [UNVERSIONED, NOT_UUIDS].concat();
    vectors("versioned_uuid", oracles::versioned_uuid, VERSIONED, &not);
}

#[test]
fn agrees_with_the_oracle() {
    // Controls: any non-space for a hex digit; the variant forgotten.
    fn any_letter(s: &str) -> bool {
        s.split('-').map(str::len).eq([8, 4, 4, 4, 12])
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }
    differential("uuid", oracles::uuid, any_letter, &seeds(), PIECES);
    differential(
        "versioned_uuid",
        oracles::versioned_uuid,
        oracles::uuid,
        &seeds(),
        PIECES,
    );
}

/// Every character in every one of the 36 places.
#[test]
fn every_place() {
    for (name, oracle) in [
        ("uuid", oracles::uuid as fn(&str) -> bool),
        ("versioned_uuid", oracles::versioned_uuid),
    ] {
        let pattern = whole(name);
        for place in 0..36 {
            for c in (0..0x100_u32).filter_map(char::from_u32) {
                let mut text: Vec<char> = VERSIONED[0].chars().collect();
                text[place] = c;
                let text: String = text.into_iter().collect();
                assert_eq!(accepts(&pattern, &text), oracle(&text), "{name}: {text:?}");
            }
        }
    }
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("uuid");
    explains_clean("versioned_uuid");
}

#[test]
fn hostile_inputs_stay_linear() {
    for name in ["uuid", "versioned_uuid"] {
        for (label, unit) in [
            ("hex", "a"),
            ("near", "f81d4fae-7dec-11d0-a765-00a0c91e6bf-"),
            ("dashes", "-"),
            ("non-ASCII", "é"),
        ] {
            linear(label, name, |n| unit.repeat(n / unit.len()));
        }
    }
}

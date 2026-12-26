//! Inputs written to break a decoder, each with the reason it is refused.

use std::vec;
use std::vec::Vec;

use crate::fragment::{split, Fragment, Reassembler};
use crate::handshake::Handshake;
use crate::reply::{ErrorReply, Info, Status};
use crate::request::Request;
use crate::sealed::Sealed;
use crate::CodecError::{Malformed, TooLarge};

#[test]
fn hostile_messages_are_refused() {
    let cases: &[(&str, &[u8])] = &[
        ("empty", &[]),
        ("unknown type", &[0x7e]),
        ("a type and half a header", &[0x25, 1, 0]),
        ("length past the end", &[0x25, 1, 0xff, 0xff, 0]),
        ("length one past the end", &[0x21, 1, 0, 2, 5]),
        ("trailing byte", &[0x21, 1, 0, 1, 5, 0]),
        ("required field missing", &[0x21]),
        ("integer too wide", &[0x21, 1, 0, 2, 0, 5]),
        ("integer too narrow", &[0x21, 1, 0, 0]),
        ("unknown critical field", &[0x20, 0x7f, 0, 0]),
        ("duplicate optional field", &[0x20, 0x80, 0, 0, 0x80, 0, 0]),
        ("descending tags", &[0x20, 0x81, 0, 0, 0x80, 0, 0]),
        ("identify too long", &[0x21, 1, 0, 1, 31]),
    ];
    for (why, input) in cases {
        assert_eq!(Request::decode(input), Err(Malformed), "{why}");
        assert_eq!(Handshake::decode(input), Err(Malformed), "{why}");
    }
    assert_eq!(ErrorReply::decode(&[]), Err(Malformed));
    assert_eq!(ErrorReply::decode(&[0x3e, 1, 0, 2, 0, 1]), Err(Malformed));
    assert_eq!(ErrorReply::decode(&[0x3f, 1, 0, 1, 0]), Err(Malformed));
    assert_eq!(Info::decode_body(&[]), Err(Malformed));
    assert_eq!(Status::decode_body(&[1, 0, 0]), Err(Malformed));
}

/// Builds `SetCredentials` by hand so that single rules can be broken.
fn credentials(ssid: &[u8], security: &[u8], passphrase: &[u8], hidden: u8, pad: u8) -> Vec<u8> {
    let mut m = vec![0x24];
    let field = |m: &mut Vec<u8>, tag: u8, value: &[u8]| {
        m.push(tag);
        m.extend((value.len() as u16).to_be_bytes());
        m.extend(value);
    };
    field(&mut m, 1, &[1; 16]);
    field(&mut m, 2, ssid);
    field(&mut m, 3, security);
    field(&mut m, 4, passphrase);
    field(&mut m, 5, &[hidden]);
    field(&mut m, 6, &[0]);
    let padding = vec![pad; 192 - m.len() - 3];
    field(&mut m, 0x80, &padding);
    m
}

#[test]
fn hostile_credentials_are_refused() {
    let good = credentials(b"n", &[1], b"12345678", 0, 0);
    assert!(Request::decode(&good).is_ok());
    let key = [b'f'; 64];
    assert!(Request::decode(&credentials(b"n", &[1], &key, 0, 0)).is_ok());
    let not_hex = [b'g'; 64];
    for (why, input) in [
        ("empty ssid", credentials(b"", &[1], b"12345678", 0, 0)),
        ("long ssid", credentials(&[0; 33], &[1], b"12345678", 0, 0)),
        ("security 3", credentials(b"n", &[3], b"12345678", 0, 0)),
        (
            "open with a passphrase",
            credentials(b"n", &[0], b"x", 0, 0),
        ),
        ("7 bytes", credentials(b"n", &[1], b"1234567", 0, 0)),
        ("unprintable", credentials(b"n", &[2], b"1234567\n", 0, 0)),
        ("64 non-hex", credentials(b"n", &[1], &not_hex, 0, 0)),
        ("64 hex with WPA3", credentials(b"n", &[2], &key, 0, 0)),
        ("65 bytes", credentials(b"n", &[1], &[b'a'; 65], 0, 0)),
        ("boolean 2", credentials(b"n", &[1], b"12345678", 2, 0)),
        (
            "padding not zero",
            credentials(b"n", &[1], b"12345678", 0, 1),
        ),
        ("one byte short", good[..191].to_vec()),
        ("one byte long", [&good[..], &[0]].concat()),
    ] {
        assert_eq!(Request::decode(&input), Err(Malformed), "{why}");
    }
}

#[test]
fn hostile_datagrams_are_dropped() {
    for input in [
        &[][..],
        &[0x50, 0, 0, 0],
        &[0x51, 0, 0, 0, 1],
        &[0x50, 0, 0, 0, 0],
        &[0x50, 0, 0, 1, 1],
        &[0x50, 0, 0, 255, 255],
    ] {
        assert_eq!(Fragment::decode(input), Err(Malformed), "{input:?}");
    }
    assert_eq!(Sealed::decode(&[0x11; 40]), Err(Malformed));
    assert_eq!(Sealed::decode(&[0x10; 8]), Err(Malformed));
    assert_eq!(Sealed::decode(&[0x10; 12]), Err(Malformed));
    assert_eq!(split(&[], 0, 20).err(), Some(Malformed));
    assert_eq!(split(&[1], 0, 19).err(), Some(Malformed));
    // 2,048 bytes in parts of 15 is 137 parts; more than 255 cannot be.
    assert_eq!(split(&[0; 2048], 0, 20).map(Iterator::count), Ok(137));
    assert_eq!(split(&[0; 4000], 0, 20).err(), Some(TooLarge));
}

#[test]
fn hostile_sequences_are_bounded() {
    let mut r = Reassembler::new();
    // A count that changes within one message.
    assert_eq!(r.push(&[0x50, 0, 0, 0, 3, 1], 0), Ok(None));
    assert_eq!(r.push(&[0x50, 0, 0, 1, 2, 2], 0), Err(Malformed));
    assert_eq!(r.deadline(), None);
    // Parts that add up to more than a message: the extra one is dropped, and
    // the partial message is kept.
    let part = |index: u8, len: usize| [&[0x50, 0, 1, index, 3][..], &vec![7; len]].concat();
    assert_eq!(r.push(&part(0, 2000), 0), Ok(None));
    assert_eq!(r.push(&part(1, 49), 0), Err(TooLarge));
    assert_eq!(r.push(&part(1, 40), 0), Ok(None));
    assert_eq!(
        r.push(&part(2, 8), 0).map(|m| m.map(<[u8]>::len)),
        Ok(Some(2048))
    );
    // Parts with nothing in them make no message.
    assert_eq!(r.push(&part(0, 0), 0), Ok(None));
    assert_eq!(r.push(&part(1, 0), 0), Ok(None));
    assert_eq!(r.push(&part(2, 0), 0), Err(Malformed));
    // A new message number abandons the old one.
    assert_eq!(r.push(&[0x50, 0, 2, 0, 2, 1], 0), Ok(None));
    assert_eq!(r.push(&[0x50, 0, 3, 0, 1, 5], 0), Ok(Some(&[5u8][..])));
    assert_eq!(r.deadline(), None);
}

/// An encoder refuses every value its decoder would refuse.
#[test]
fn encoders_refuse_what_decoders_refuse() {
    use crate::handshake::{HelloReply, U16List};
    use crate::reply::Info;
    use crate::request::{Security, SetCredentials};

    let mut out = [0u8; 256];
    let list = U16List::from_be_bytes(&[0, 1]).unwrap();
    let reply = |salt: &'static [u8], code_class: u8| {
        Handshake::HelloReply(HelloReply {
            version: 1,
            suite: 1,
            session_id: &[0; 8],
            nonce: &[0; 16],
            salt,
            iterations: 1,
            device_versions: list,
            device_suites: list,
            code_class,
        })
    };
    for bad in [reply(&[0; 15], 1), reply(&[0; 33], 1), reply(&[0; 16], 3)] {
        assert_eq!(bad.encode(&mut out), Err(Malformed));
    }
    assert!(reply(&[0; 16], 1).encode(&mut out).is_ok());

    let info = |kind: &'static [u8], version: &'static [u8]| Info {
        device_kind: kind,
        firmware_version: version,
        capability_bits: 0,
        network_state: 0,
    };
    for bad in [info(b"", b"1"), info(b"k", b""), info(&[0; 33], b"1")] {
        assert_eq!(bad.encode_body(&mut out), Err(Malformed));
    }
    // The same, read from bytes.
    for (kind, version) in [(0, 1), (1, 0), (33, 1), (1, 33)] {
        let mut body = vec![1, 0, kind];
        body.extend(vec![b'k'; usize::from(kind)]);
        body.extend([2, 0, version]);
        body.extend(vec![b'v'; usize::from(version)]);
        body.extend([3, 0, 4, 0, 0, 0, 0, 4, 0, 1, 0]);
        assert_eq!(Info::decode_body(&body), Err(Malformed));
    }

    assert_eq!(
        Request::Identify { seconds: 31 }.encode(&mut out),
        Err(Malformed)
    );
    let credentials = |ssid: &'static [u8], passphrase: &'static [u8]| {
        Request::SetCredentials(SetCredentials {
            txn: &[0; 16],
            ssid,
            security: Security::Wpa2Personal,
            passphrase,
            hidden: false,
            required_checks: 0,
        })
    };
    for bad in [
        credentials(b"", b"12345678"),
        credentials(&[0; 33], b"12345678"),
        credentials(b"n", b"short"),
        credentials(b"n", &[b'a'; 64 + 1]),
    ] {
        assert_eq!(bad.encode(&mut out), Err(Malformed));
    }

    // A short buffer gets no byte of the passphrase.
    let mut short = [0u8; 191];
    assert_eq!(
        credentials(b"n", b"12345678").encode(&mut short),
        Err(crate::CodecError::BufferTooSmall)
    );
    assert_eq!(short, [0u8; 191]);
}

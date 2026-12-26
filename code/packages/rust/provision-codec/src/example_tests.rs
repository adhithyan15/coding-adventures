//! Worked byte examples.
//!
//! PRV00 publishes **no** byte vectors. These are written by hand from the
//! layouts of its sections 5.1, 5.3, 5.4 and 5.5, so that a change of the
//! encoding cannot pass unnoticed; they are not an independent check.

use std::format;
use std::string::ToString;
use std::vec;
use std::vec::Vec;

use crate::fragment::{split, Fragment, Reassembler};
use crate::handshake::{Handshake, Hello, Refuse, U16List};
use crate::reply::{ErrorReply, Info, Status};
use crate::request::{Request, Security, SetCredentials};
use crate::sealed::Sealed;
use crate::{CodecError, ProvisionError, TimeoutStage, Warning};

fn encoded(write: impl FnOnce(&mut [u8]) -> Result<usize, CodecError>) -> Vec<u8> {
    let mut out = [0u8; 2048];
    let n = write(&mut out).expect("valid");
    out[..n].to_vec()
}

#[test]
fn every_handshake_message_round_trips() {
    let versions = U16List::from_be_bytes(&[0, 1]).unwrap();
    assert_eq!(versions.iter().collect::<Vec<_>>(), [1]);
    assert_eq!(versions.as_be_bytes(), [0, 1]);
    let hello = Handshake::Hello(Hello {
        versions,
        suites: versions,
        nonce: &[0xaa; 16],
    });
    let bytes = encoded(|o| hello.encode(o));
    let mut expected = vec![0x01, 1, 0, 2, 0, 1, 2, 0, 2, 0, 1, 3, 0, 16];
    expected.extend([0xaa; 16]);
    assert_eq!(bytes, expected);

    let others = [
        Handshake::HelloReply(crate::handshake::HelloReply {
            version: 1,
            suite: 1,
            session_id: &[2; 8],
            nonce: &[3; 16],
            salt: &[4; 32],
            iterations: 10_000,
            device_versions: versions,
            device_suites: versions,
            code_class: 2,
        }),
        Handshake::ShareP { share_p: &[5; 65] },
        Handshake::ShareV {
            share_v: &[6; 65],
            confirm_v: &[7; 32],
        },
        Handshake::ConfirmP {
            confirm_p: &[8; 32],
        },
        Handshake::Refuse(Refuse {
            code: 0x0102,
            retry_after_seconds: None,
        }),
        Handshake::Refuse(Refuse {
            code: 3,
            retry_after_seconds: Some(3600),
        }),
    ];
    for message in others.into_iter().chain([hello]) {
        let bytes = encoded(|o| message.encode(o));
        let read = Handshake::decode(&bytes).expect("its own bytes");
        assert_eq!((read.value, read.skipped), (message, 0));
        assert!(format!("{message:?}").ends_with("(..)"));
        match message {
            Handshake::Hello(h) => {
                assert_eq!(format!("{h:?} {:?}", h.versions), "Hello(..) U16List(..)")
            }
            Handshake::HelloReply(r) => assert_eq!(format!("{r:?}"), "HelloReply(..)"),
            Handshake::Refuse(r) => assert_eq!(format!("{r:?}"), "Refuse(..)"),
            _ => {}
        }
        // No room, at every length short of enough.
        for short in 0..bytes.len() {
            assert_eq!(
                message.encode(&mut vec![0; short]),
                Err(CodecError::BufferTooSmall)
            );
        }
    }
}

#[test]
fn every_request_round_trips() {
    let txn = [9; 16];
    let credentials = SetCredentials {
        txn: &txn,
        ssid: b"example",
        security: Security::Wpa2Personal,
        passphrase: &[b'A'; 64],
        hidden: true,
        required_checks: 3,
    };
    let requests = [
        Request::GetInfo,
        Request::Identify { seconds: 30 },
        Request::Scan,
        Request::GetScan { page: 3 },
        Request::SetCredentials(credentials),
        Request::Apply { txn: &txn },
        Request::GetStatus { txn: &txn },
        Request::Commit { txn: &txn },
        Request::Abort { txn: &txn },
        Request::Close,
    ];
    for (kind, request) in (0x20u8..).zip(requests) {
        let bytes = encoded(|o| request.encode(o));
        assert_eq!(bytes[0], kind);
        let read = Request::decode(&bytes).expect("its own bytes");
        assert_eq!((read.value, read.skipped), (request, 0));
        for short in 0..bytes.len() {
            assert_eq!(
                request.encode(&mut vec![0; short]),
                Err(CodecError::BufferTooSmall)
            );
        }
    }
    assert_eq!(
        encoded(|o| Request::Identify { seconds: 5 }.encode(o)),
        [0x21, 1, 0, 1, 5]
    );
    // SetCredentials: the padding starts where the fields end.
    let bytes = encoded(|o| Request::SetCredentials(credentials).encode(o));
    assert_eq!(bytes.len(), 192);
    let at = 1 + 19 + 10 + 4 + 67 + 4 + 4;
    assert_eq!(bytes[at..at + 3], [0x80, 0, (192 - at - 3) as u8]);
    assert!(bytes[at + 3..].iter().all(|&b| b == 0));
}

#[test]
fn replies_round_trip() {
    let error = ErrorReply { code: 0x0203 };
    let bytes = encoded(|o| error.encode(o));
    assert_eq!(bytes, [0x3f, 1, 0, 2, 2, 3]);
    assert_eq!(ErrorReply::decode(&bytes).unwrap().value, error);

    let info = Info {
        device_kind: b"sensor",
        firmware_version: b"0.1",
        capability_bits: 5,
        network_state: 1,
    };
    let bytes = encoded(|o| info.encode_body(o));
    assert_eq!(Info::decode_body(&bytes).unwrap().value, info);
    assert_eq!(format!("{info:?}"), "Info(..)");

    let status = Status {
        txn: &[1; 16],
        phase: 2,
        stage: 3,
        error: 4,
        warnings: 5,
        detail_confidence: 1,
        rollback_seconds: 120,
    };
    let body = encoded(|o| status.encode_body(o));
    assert_eq!(Status::decode_body(&body).unwrap().value, status);
    for short in 0..body.len() {
        assert!(status.encode_body(&mut vec![0; short]).is_err());
    }
    for short in 0..bytes.len() {
        assert!(info.encode_body(&mut vec![0; short]).is_err());
    }
    for short in 0..6 {
        assert!(error.encode(&mut vec![0; short]).is_err());
    }
}

#[test]
fn the_sealed_envelope() {
    let sealed = Sealed {
        session_id: &[1, 2, 3, 4, 5, 6, 7, 8],
        counter: 9,
        ciphertext: &[0xcc; 17],
    };
    let bytes = encoded(|o| sealed.encode(o));
    assert_eq!(
        bytes[..17],
        [0x10, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 0, 0, 0, 9]
    );
    assert_eq!(sealed.header(), bytes[..17]);
    assert_eq!(Sealed::decode(&bytes), Ok(sealed));
    assert_eq!(format!("{sealed:?}"), "Sealed(..)");
    for short in 0..bytes.len() {
        assert!(sealed.encode(&mut vec![0; short]).is_err());
    }
}

#[test]
fn fragments_of_a_message() {
    let message: Vec<u8> = (0..40).collect();
    let parts: Vec<_> = split(&message, 0x0102, 20).unwrap().collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(format!("{:?}", parts[2]), "Fragment(msg 258, 2/3)");
    let first = encoded(|o| parts[0].encode(o));
    assert_eq!(first[..5], [0x50, 1, 2, 0, 3]);
    assert_eq!(Fragment::decode(&first), Ok(parts[0]));
    for short in 0..first.len() {
        assert!(parts[0].encode(&mut vec![0; short]).is_err());
    }
    let mut r = Reassembler::new();
    for part in parts.iter().rev() {
        let datagram = encoded(|o| part.encode(o));
        if let Some(whole) = r.push(&datagram, 1).unwrap() {
            assert_eq!(whole, message);
        }
    }
    assert_eq!(r.deadline(), None);
    assert_eq!(format!("{r:?}"), "Reassembler(..)");
}

#[test]
fn errors_have_names_and_no_numbers() {
    assert_eq!(
        ProvisionError::from(CodecError::Malformed),
        ProvisionError::Malformed
    );
    assert_eq!(
        ProvisionError::from(CodecError::TooLarge),
        ProvisionError::TooLarge
    );
    assert_eq!(
        ProvisionError::from(CodecError::BufferTooSmall),
        ProvisionError::Internal
    );
    assert_eq!(
        ProvisionError::Timeout(TimeoutStage::Response).to_string(),
        "Timeout(Response)"
    );
    for error in [
        CodecError::Malformed,
        CodecError::TooLarge,
        CodecError::BufferTooSmall,
    ] {
        assert!(error.to_string().starts_with("provisioning record: "));
    }
    assert_ne!(Warning::NoInternet, Warning::RestoreFailed);
}

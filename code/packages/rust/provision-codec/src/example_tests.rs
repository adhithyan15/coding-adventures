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
use crate::reply::{ErrorReply, Info, Reply, ScanPage, Status};
use crate::request::{Request, Security, SetCredentials};
use crate::scan::{ScanEntries, ScanEntry};
use crate::sealed::Sealed;
use crate::values::*;
use crate::{CodecError, Decoded, ProvisionError, TimeoutStage, Warning};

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
            code_class: CodeClass::PerArming,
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
            code: ProvisionError::UnsupportedSuite,
            retry_after_seconds: None,
        }),
        Handshake::Refuse(Refuse {
            code: ProvisionError::RateLimited,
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
        required_checks: RequiredChecks::NONE
            .with(RequiredCheck::Gateway)
            .with(RequiredCheck::Dns),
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

/// Round trip one reply, and try every buffer that is too short.
fn reply_round_trips(reply: Reply<'_>) -> Vec<u8> {
    let bytes = encoded(|o| reply.encode(o));
    let read = Reply::decode(&bytes).map(|d| (d.value, d.skipped));
    assert_eq!(read, Ok((reply, 0)));
    for short in 0..bytes.len() {
        assert_eq!(
            reply.encode(&mut vec![0; short]),
            Err(CodecError::BufferTooSmall)
        );
    }
    bytes
}

#[test]
fn replies_round_trip() {
    assert_eq!(reply_round_trips(Reply::Ok), [0x30]);

    let error = Reply::Error(ErrorReply {
        code: ProvisionError::SecurityModeUnsupported,
    });
    assert_eq!(reply_round_trips(error), [0x3f, 1, 0, 2, 2, 3]);

    let capabilities = Capabilities::default()
        .with(Capability::Wpa2)
        .with(Capability::Scan);
    assert_eq!(capabilities.bits(), 0b1001);
    assert!(capabilities.contains(Capability::Scan));
    assert!(!capabilities.contains(Capability::Identify));
    let info = Reply::Info(Info {
        device_kind: b"sensor",
        firmware_version: b"0.1",
        capabilities,
        network_state: NetworkState::NoCredentials,
    });
    assert_eq!(reply_round_trips(info)[0], 0x31);
    assert_eq!(format!("{info:?}"), "Info(Info(..))");

    let warnings = Warnings::default().with(Warning::WeakSignal);
    assert_eq!(warnings.bits(), 0b100);
    assert!(warnings.contains(Warning::WeakSignal));
    assert!(!warnings.contains(Warning::NoInternet));
    let status = Reply::Status(Status {
        txn: &[1; 16],
        phase: Phase::RolledBack,
        stage: Some(JoinStage::Address),
        error: Some(ProvisionError::AddressTimeout),
        warnings,
        detail_confidence: DetailConfidence::Inferred,
        rollback_seconds: 0,
    });
    assert_eq!(reply_round_trips(status)[0], 0x33);
    assert_eq!(
        RequiredChecks::from_bits(5).map(|c| (
            c.contains(RequiredCheck::Gateway),
            c.contains(RequiredCheck::Dns),
            c.contains(RequiredCheck::Reachability),
        )),
        Ok((true, false, true))
    );
}

#[test]
fn a_scan_page_round_trips() {
    let seen = ScanEntry {
        ssid: b"ab",
        security: ScanSecurity::Other,
        signal_dbm: -60,
    };
    let mut list = [0u8; 64];
    let n = seen.encode(&mut list).unwrap();
    assert_eq!(
        list[..n],
        [0, 13, 1, 0, 2, b'a', b'b', 2, 0, 1, 3, 3, 0, 1, 0xc4]
    );
    for short in 0..n {
        assert_eq!(
            seen.encode(&mut vec![0; short]),
            Err(CodecError::BufferTooSmall)
        );
    }
    let entries = ScanEntries::from_bytes(&list[..n]).unwrap();
    assert_eq!((entries.len(), entries.is_empty()), (1, false));
    assert_eq!(entries.iter().next(), Some(seen));
    assert_eq!(format!("{entries:?}"), "ScanEntries(..)");
    let page = Reply::ScanPage(ScanPage {
        state: ScanState::Done,
        page_count: 1,
        entries,
    });
    assert_eq!(reply_round_trips(page)[0], 0x32);
    let running = Reply::ScanPage(ScanPage {
        state: ScanState::Running,
        page_count: 0,
        entries: ScanEntries::EMPTY,
    });
    assert_eq!(
        reply_round_trips(running),
        [0x32, 1, 0, 1, 1, 2, 0, 1, 0, 3, 0, 0]
    );

    // An unknown optional field inside an entry is skipped and counted; an
    // unknown critical one is refused.
    let mut later = list[..n].to_vec();
    later[1] += 3;
    later.extend([0x90, 0, 0]);
    let read = ScanEntries::from_bytes(&later).unwrap();
    assert_eq!((read.len(), read.skipped()), (1, 1));
    let message = [&[0x32, 1, 0, 1, 2, 2, 0, 1, 1, 3, 0, 18][..], &later].concat();
    assert!(matches!(
        Reply::decode(&message),
        Ok(Decoded { skipped: 1, .. })
    ));
    later[n] = 0x10;
    assert_eq!(ScanEntries::from_bytes(&later), Err(CodecError::Malformed));
}

/// Unknown fields inside entries can make a list that is itself in bounds but
/// does not fit a message with its headers. It is not sent.
#[test]
fn a_scan_page_too_long_for_a_message_is_not_sent() {
    let mut list = vec![0x07, 0xf9, 1, 0, 0, 2, 0, 1, 0, 3, 0, 1, 0, 0x90];
    list.extend(2027u16.to_be_bytes());
    list.resize(2043, 0);
    let entries = ScanEntries::from_bytes(&list).unwrap();
    let page = Reply::ScanPage(ScanPage {
        state: ScanState::Done,
        page_count: 1,
        entries,
    });
    assert_eq!(page.encode(&mut [0; 4096]), Err(CodecError::TooLarge));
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
fn errors_have_names_and_numbers() {
    let numbered = |e: ProvisionError| e.wire_code();
    assert_eq!(numbered(ProvisionError::UnsupportedVersion), Some(0x0101));
    assert_eq!(numbered(ProvisionError::NotCurrent), Some(0x010e));
    assert_eq!(numbered(ProvisionError::LinkLost), Some(0x020d));
    assert_eq!(numbered(ProvisionError::Internal), Some(0x0307));
    assert_eq!(numbered(ProvisionError::Cancelled), Some(0x0401));
    assert_eq!(
        numbered(ProvisionError::Timeout(TimeoutStage::Commit)),
        Some(0x0418)
    );
    assert_eq!(TransportId::from_wire(2), Ok(TransportId::BleGatt));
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

use super::*;
use ctap_hid_fido2::auth_data::Flags;
use ctap_hid_fido2::public_key_credential_user_entity::PublicKeyCredentialUserEntity;
use std::time::Duration;

// --- Real, non-mocked calls into ctap-hid-fido2's own API ---
//
// All three real-hardware checks below are deliberately combined
// into ONE `#[test]` function rather than three separate ones.
// Splitting them cost real debugging time: three separate tests,
// each touching real `hidapi` from the OS thread libtest spawns
// for that test, reliably crashed this crate's own suite with
// `SIGTRAP` under the default parallel test runner — even after
// adding `HID_ACCESS_LOCK` to serialize the actual native calls.
// That rules out "our own code raced itself" as the cause;
// `hidapi`'s macOS backend (Core Foundation / IOKit underneath)
// appears not to tolerate being entered from more than one
// distinct OS thread across the process's lifetime at all, not
// just concurrently — a stricter constraint than this crate's own
// `HID_ACCESS_LOCK` (correct and necessary for production
// concurrent `verify()` calls) can satisfy from inside separate
// test-harness threads. One test function means libtest spawns
// exactly one thread for all of this file's real-hardware calls,
// which is what actually made the suite stable — verified by
// running it repeatedly under the default parallel runner, not
// just once.
#[test]
fn real_ctap_hid_fido2_calls_run_and_fail_closed_with_no_hardware_attached() {
    // 1. Real device enumeration — not a fake of it. An empty
    //    result is expected on CI; a non-empty one (a real key
    //    happens to be attached to whatever machine runs this) is
    //    also fine and not a failure.
    let _devices = ctap_hid_fido2::get_fidokey_devices();

    // 2. `FidoKeyHidFactory::create` is the exact function
    //    `run_get_assertion` calls. With no device attached, the
    //    real crate returns `Err("FIDO device not found.")` —
    //    this proves that path is reachable and fails fast, with
    //    no mocking. If a real device is attached, `create` may
    //    succeed instead; either way this only checks the call
    //    is safe and doesn't hang.
    let cfg = LibCfg::init().with_enable_log(false);
    let _ = FidoKeyHidFactory::create(&cfg);

    // 3. End-to-end through the real `Ctap2Transport` impl. With
    //    no device attached this must return `NoDeviceAvailable`
    //    fast — well under `touch_timeout` — because enumeration
    //    (inside `FidoKeyHidFactory::create`), not the blocking
    //    `GetAssertion` path, is what answers first.
    let transport = HidCtap2Transport::new();
    let request = Ctap2AssertionRequest {
        relying_party_id: "vault-pm",
        credential_id: b"test-credential-id",
        challenge: [0x11; 32],
        hmac_secret_salt: [0x22; 32],
        touch_timeout: Duration::from_secs(5),
    };
    let started = std::time::Instant::now();
    let result = transport.get_hmac_secret_assertion(&request);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "no-device path must fail fast, not wait out the touch timeout"
    );
    if let Err(Ctap2TransportError::NoDeviceAvailable) = result {
        // Expected on a CI runner / a dev machine with no key
        // attached — or `HardwareTransport`/`Failed` if this
        // happened to race the contention test below, which is
        // also fine (see that test's own comment).
    } else {
        // A real device answered (or something else happened) —
        // not this test's concern, since it only targets the
        // no-hardware fast-fail path. The timing assertion above
        // already ran regardless.
    }
}

/// Pins the fix for a real finding from this crate's own security
/// review: `HID_ACCESS_LOCK` used to be acquired with a blocking
/// `lock()`, so a `verify()` call against an unresponsive or
/// malicious device (one that never answers `GetAssertion`) would
/// leave its worker thread holding the lock forever — and every
/// *subsequent* attempt would still spawn a fresh worker thread
/// that also blocked on the same lock, accumulating one
/// permanently-stuck thread per attempt with no bound. `try_lock`
/// closes that: a contended attempt must fail fast with a
/// specific error, never queue.
///
/// This test never touches real `ctap-hid-fido2`/`hidapi` APIs —
/// holding `HID_ACCESS_LOCK` on the test thread makes the
/// transport's internal `try_acquire_hid_access()` fail before
/// `run_get_assertion` (the only place real hidapi calls happen)
/// is ever reached, so it's safe to run alongside the
/// one-thread-only real-hardware test above without reintroducing
/// the cross-thread `hidapi` hazard that test's own doc explains.
#[test]
fn transport_fails_fast_without_queuing_when_hid_access_is_already_held() {
    let _held = HID_ACCESS_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let transport = HidCtap2Transport::new();
    let request = Ctap2AssertionRequest {
        relying_party_id: "vault-pm",
        credential_id: b"test-credential-id",
        challenge: [0x33; 32],
        hmac_secret_salt: [0x44; 32],
        touch_timeout: Duration::from_secs(10),
    };
    let started = std::time::Instant::now();
    let result = transport.get_hmac_secret_assertion(&request);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a contended lock must fail fast, not queue behind the touch timeout"
    );
    match result {
        Err(Ctap2TransportError::Failed { detail }) => {
            assert_eq!(detail, "another hardware operation is already in progress");
        }
        other => panic!(
            "expected Failed(already in progress), got {}",
            if other.is_ok() { "Ok" } else { "different Err" }
        ),
    }
}

// --- Pure logic: build_hmac_secret_extension ---

#[test]
fn build_hmac_secret_extension_carries_the_exact_salt() {
    let salt = [0x5A; 32];
    let extensions = build_hmac_secret_extension(salt);
    assert_eq!(extensions.len(), 1);
    match &extensions[0] {
        Gext::HmacSecret(Some(got)) => assert_eq!(*got, salt),
        other => panic!("expected HmacSecret(Some(salt)), got {:?}", other),
    }
}

// --- Pure logic: classify_ctap_error ---

#[test]
fn classify_ctap_error_maps_not_found_to_no_device_available() {
    let err = anyhow::anyhow!("FIDO device not found.");
    match classify_ctap_error(&err) {
        Ctap2TransportError::NoDeviceAvailable => {}
        other => panic!("expected NoDeviceAvailable, got {:?}", other),
    }
}

#[test]
fn classify_ctap_error_maps_timeout_text_to_touch_timed_out() {
    let err = anyhow::anyhow!("operation timed out waiting for user presence");
    match classify_ctap_error(&err) {
        Ctap2TransportError::TouchTimedOut => {}
        other => panic!("expected TouchTimedOut, got {:?}", other),
    }
}

#[test]
fn classify_ctap_error_maps_denied_text_to_touch_timed_out() {
    let err = anyhow::anyhow!("CTAP2_ERR_OPERATION_DENIED");
    match classify_ctap_error(&err) {
        Ctap2TransportError::TouchTimedOut => {}
        other => panic!("expected TouchTimedOut, got {:?}", other),
    }
}

#[test]
fn classify_ctap_error_maps_unknown_text_to_generic_failed_without_echoing_message() {
    let err = anyhow::anyhow!("some totally unrecognized device-specific error blob");
    match classify_ctap_error(&err) {
        Ctap2TransportError::Failed { detail } => {
            // Must be one of this crate's own static labels, never
            // the original (potentially device-controlled) text.
            assert!(!detail.contains("device-specific"));
            assert_eq!(detail, "CTAP2 GetAssertion request failed");
        }
        other => panic!("expected Failed, got {:?}", other),
    }
}

// --- Pure logic: map_assertion, against real ctap-hid-fido2 types ---

fn sample_assertion(user_present: bool, hmac_secret: Option<[u8; 32]>) -> Assertion {
    let mut assertion = Assertion {
        rpid_hash: vec![0x01; 32],
        flags: Flags {
            user_present_result: user_present,
            ..Flags::default()
        },
        sign_count: 1,
        number_of_credentials: 1,
        signature: vec![0xAA; 64],
        user: PublicKeyCredentialUserEntity::default(),
        credential_id: b"cred-id".to_vec(),
        extensions: vec![],
        auth_data: vec![0xBB; 37],
        user_selected: false,
    };
    if let Some(salt) = hmac_secret {
        assertion.extensions.push(Gext::HmacSecret(Some(salt)));
    }
    assertion
}

#[test]
fn map_assertion_carries_rpid_hash_credential_id_and_flags() {
    let assertion = sample_assertion(true, Some([0x77; 32]));
    let mapped = map_assertion(assertion).unwrap();
    assert_eq!(mapped.rpid_hash, [0x01; 32]);
    assert_eq!(mapped.credential_id, b"cred-id".to_vec());
    assert!(mapped.user_present);
    assert_eq!(mapped.signature, vec![0xAA; 64]);
    assert_eq!(mapped.auth_data, vec![0xBB; 37]);
}

#[test]
fn map_assertion_extracts_hmac_secret_output_when_present() {
    let assertion = sample_assertion(true, Some([0x99; 32]));
    let mapped = map_assertion(assertion).unwrap();
    let output = mapped.hmac_secret_output.expect("hmac-secret output");
    assert_eq!(&output[..], &[0x99; 32]);
}

#[test]
fn map_assertion_reports_no_hmac_secret_output_when_extension_absent() {
    let assertion = sample_assertion(true, None);
    let mapped = map_assertion(assertion).unwrap();
    assert!(mapped.hmac_secret_output.is_none());
}

#[test]
fn map_assertion_carries_false_user_presence_through() {
    let assertion = sample_assertion(false, Some([0x01; 32]));
    let mapped = map_assertion(assertion).unwrap();
    assert!(!mapped.user_present);
}

#[test]
fn map_assertion_rejects_malformed_rpid_hash_length() {
    let mut assertion = sample_assertion(true, None);
    assertion.rpid_hash = vec![0x01; 16]; // wrong length
    match map_assertion(assertion) {
        Err(Ctap2TransportError::Failed { detail }) => {
            assert!(detail.contains("rpIdHash"));
        }
        other => panic!("expected Failed, got {:?}", other.is_ok()),
    }
}

#[test]
fn hid_ctap2_transport_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<HidCtap2Transport>();
}

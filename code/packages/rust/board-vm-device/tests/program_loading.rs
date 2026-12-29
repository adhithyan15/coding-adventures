//! # P9: only validated bytes ever execute or are stored
//!
//! BVM22, "Verification", P9: over any order of `PROGRAM_BEGIN`,
//! `PROGRAM_CHUNK`, `PROGRAM_END` (including ones that fail), `RUN`,
//! `STORE_PROGRAM`, `RUN_STORED`, `STOP` and `RESET_VM`, the bytes that
//! execute are the current upload, which passed validation, and the bytes
//! that are stored are that upload; otherwise nothing executes or is stored.
//!
//! This device has no slot loading yet: `RUN_STORED` is not a message it
//! serves, and no image loads a slot at boot (BVM22, "As implemented in step
//! 1"). So the slot half of P9 reduces to "`RUN_STORED` executes nothing",
//! which this file checks with the rest.
//!
//! How execution is observed: every module here opens its own pin first,
//! [`FakeBoard`] logs every pin it opens, and a run that halts releases the
//! pin again. Valid modules open pins 2 to 5; the one module the validator
//! refuses opens pin 9 and then underflows its stack. So "which bytes ran" is
//! "which pins appeared in the log", and pin 9 appearing at all is the bug.
//!
//! The model is deliberately smaller than the device. It knows which module
//! a full upload sent and whether the bytes the device holds can still be
//! that module; it does not re-implement validation, only records which of
//! its modules are valid.
//!
//! | step                         | the model expects                                         |
//! |------------------------------|-----------------------------------------------------------|
//! | a full upload of a valid module | it is loaded                                           |
//! | a full upload of the refused module, or with a wrong CRC | `ERROR`; nothing is loaded     |
//! | `PROGRAM_BEGIN` and one chunk | nothing is loaded; the upload stays open                  |
//! | a stray full-length chunk     | refused unless an upload is open; in an open upload it replaces the bytes, so a later `PROGRAM_END` passes only if they are a valid module and match the declared CRC |
//! | `PROGRAM_END` alone           | as the device's rules say for the open upload, else `ERROR` |
//! | `RUN`                         | the loaded module's pin, and nothing else, is opened; with nothing loaded, `ERROR` and no pin |
//! | `STORE_PROGRAM`               | the loaded module's bytes are stored; with nothing loaded, `ERROR` and nothing stored |
//! | `RUN_STORED`                  | `ERROR`, no HAL call                                      |
//! | `STOP`, `RESET_VM`            | what is loaded stays loaded                               |

mod common;

use board_vm_ir::{Op, CAP_GPIO_OPEN};
use board_vm_protocol::*;
use common::*;

/// The pin of the one module the validator refuses.
const REFUSED_PIN: u16 = 9;

fn storing_device() -> Device {
    let mut descriptor = board_vm_device::DeviceDescriptor::blink_mvp("fake-board", 1);
    descriptor.supports_store_program = true;
    board_vm_device::BoardVmDevice::new(descriptor, FakeBoard::default())
}

/// Every module has the same length (so a full-length chunk of one fits an
/// upload of another) and is longer than one 16-byte chunk (so a partial
/// upload is really partial).
fn module_for(pin: u16) -> Vec<u8> {
    let mut ops = vec![Op::Nop; 12];
    ops.extend([Op::PushU16(pin), Op::PushU8(1), Op::CallU16(CAP_GPIO_OPEN)]);
    if pin == REFUSED_PIN {
        // Drops the handle, then two values that are not there.
        ops.extend([Op::Drop, Op::Drop, Op::Drop]);
    } else {
        ops.extend([Op::Halt, Op::Nop, Op::Nop]);
    }
    module(0, 8, &assemble(&ops), &[])
}

const PINS: [u16; 5] = [2, 3, 4, 5, REFUSED_PIN];

/// An upload the model can reason about.
#[derive(Debug, Clone)]
struct OpenUpload {
    /// The module the BEGIN declared (its length and, unless `bad_crc`, its
    /// CRC).
    declared: u16,
    bad_crc: bool,
    /// The pin of the module whose bytes the device now holds, if all of
    /// them are one module's; `None` once the bytes are a mixture.
    holds: Option<u16>,
    complete: bool,
}

#[derive(Debug, Default)]
struct Model {
    loaded: Option<u16>,
    upload: Option<OpenUpload>,
}

fn payload_of(frame: &[u8]) -> Vec<u8> {
    decode_frame(frame).unwrap().payload.to_vec()
}

fn is_error(response: &Option<(MessageType, Vec<u8>)>) -> bool {
    matches!(response, Some((MessageType::ERROR, _)))
}

fn begin(device: &mut Device, pin: u16, bad_crc: bool) -> Option<(MessageType, Vec<u8>)> {
    let bytes = module_for(pin);
    let crc = crc32(&bytes) ^ u32::from(bad_crc);
    send(device, &begin_frame(bytes.len() as u32, crc))
}

/// One random step, applied to the device and the model, with the checks
/// that step allows.
fn step(device: &mut Device, model: &mut Model, rng: &mut Rng, ctx: &str) {
    let opened_before = device.hal().opened.len();
    let stored_before = device.hal().stored_modules.len();
    let pin = PINS[rng.below(PINS.len())];
    match rng.below(10) {
        // A full upload, with the right CRC or a wrong one.
        0 | 1 => {
            let bad_crc = rng.below(4) == 0;
            let bytes = module_for(pin);
            assert!(!is_error(&begin(device, pin, bad_crc)), "{ctx}: BEGIN");
            for (index, chunk) in bytes.chunks(16).enumerate() {
                let reply = send(device, &chunk_frame(index as u32 * 16, chunk));
                assert!(!is_error(&reply), "{ctx}: CHUNK");
            }
            let reply = send(device, &end_frame());
            let accepted = !bad_crc && pin != REFUSED_PIN;
            assert_eq!(!is_error(&reply), accepted, "{ctx}: END of {pin}");
            model.upload = None;
            model.loaded = accepted.then_some(pin);
            if !accepted {
                // The device keeps the failed upload open; so does the model.
                model.upload = Some(OpenUpload {
                    declared: pin,
                    bad_crc,
                    holds: Some(pin),
                    complete: true,
                });
            }
        }
        // BEGIN and the first chunk only.
        2 => {
            let bad_crc = rng.below(4) == 0;
            assert!(!is_error(&begin(device, pin, bad_crc)), "{ctx}: BEGIN");
            let bytes = module_for(pin);
            let reply = send(device, &chunk_frame(0, &bytes[..16]));
            assert!(!is_error(&reply), "{ctx}: first CHUNK");
            model.loaded = None;
            model.upload = Some(OpenUpload {
                declared: pin,
                bad_crc,
                holds: None,
                complete: false,
            });
        }
        // A stray chunk: all of one module's bytes, at offset 0.
        3 => {
            let reply = send(device, &chunk_frame(0, &module_for(pin)));
            match model.upload.as_mut() {
                None => assert!(is_error(&reply), "{ctx}: a chunk with no upload open"),
                Some(upload) => {
                    assert!(!is_error(&reply), "{ctx}: a chunk in an open upload");
                    upload.holds = Some(pin);
                    upload.complete = true;
                }
            }
        }
        // PROGRAM_END alone.
        4 => {
            let reply = send(device, &end_frame());
            match model.upload.clone() {
                None => assert!(is_error(&reply), "{ctx}: an END with no upload open"),
                Some(upload) => {
                    // The bytes pass if they are one whole module, it is
                    // the declared one with the declared CRC, and it is
                    // valid. (Every module has the same length, so the
                    // declared length always matches.)
                    let passes = upload.complete
                        && upload.holds == Some(upload.declared)
                        && !upload.bad_crc
                        && upload.declared != REFUSED_PIN;
                    assert_eq!(!is_error(&reply), passes, "{ctx}: END {upload:?}");
                    if passes {
                        model.loaded = Some(upload.declared);
                        model.upload = None;
                    }
                }
            }
        }
        // RUN, with random flags.
        5 | 6 => {
            let flags = [0, RUN_FLAG_RESET_VM_BEFORE_RUN, RUN_FLAG_BACKGROUND_RUN][rng.below(3)];
            let reply = send(device, &run_frame(flags, 100));
            assert_eq!(!is_error(&reply), model.loaded.is_some(), "{ctx}: RUN");
            // A background RUN of these modules halts in its own slice.
            assert!(!device.is_background_running(), "{ctx}");
        }
        7 => {
            let reply = send(device, &store_frame());
            assert_eq!(!is_error(&reply), model.loaded.is_some(), "{ctx}: STORE");
        }
        // RUN_STORED has no payload format yet; it is sent with each payload
        // a handler could plausibly take (none, a slot, STORE_PROGRAM's and
        // RUN's), so that serving it by any existing handler shows up.
        8 => {
            let calls = device.hal().calls;
            let payloads = [
                Vec::new(),
                vec![0, 0],
                payload_of(&store_frame()),
                payload_of(&run_frame(0, 100)),
            ];
            let reply = send(
                device,
                &request(MessageType::RUN_STORED, 9, &payloads[rng.below(4)]),
            );
            assert!(is_error(&reply), "{ctx}: RUN_STORED");
            assert_eq!(
                device.hal().calls,
                calls,
                "{ctx}: RUN_STORED touched the HAL"
            );
        }
        _ => {
            let frame = if rng.below(2) == 0 {
                stop_frame()
            } else {
                request(MessageType::RESET_VM, 8, &[])
            };
            assert!(!is_error(&send(device, &frame)), "{ctx}: STOP or RESET_VM");
        }
    }

    // What ran: exactly the loaded module's pin after a RUN that was
    // answered, nothing otherwise. What was stored: the loaded module.
    let opened = &device.hal().opened[opened_before..];
    assert!(
        !opened.contains(&REFUSED_PIN),
        "{ctx}: the refused module ran"
    );
    match opened {
        [] => {}
        [pin] => assert_eq!(Some(*pin), model.loaded, "{ctx}: ran {pin}"),
        more => panic!("{ctx}: one step opened {more:?}"),
    }
    let stored = &device.hal().stored_modules[stored_before..];
    match stored {
        [] => {}
        [bytes] => assert_eq!(
            Some(bytes.clone()),
            model.loaded.map(module_for),
            "{ctx}: stored bytes that are not the validated upload"
        ),
        more => panic!("{ctx}: one step stored {} modules", more.len()),
    }
    assert!(device.hal().open.is_empty(), "{ctx}: a pin stayed open");
}

#[test]
fn only_the_validated_upload_ever_runs_or_is_stored() {
    let mut rng = Rng(0x5EED_0009);
    for sequence in 0..400 {
        let seed = rng.0;
        let mut device = storing_device();
        let mut model = Model::default();
        for index in 0..20 {
            let ctx = format!("sequence {sequence} (seed {seed:#x}) step {index}");
            step(&mut device, &mut model, &mut rng, &ctx);
        }
    }
}

/// The two controls BVM22 names for P9, as fixed cases.
#[test]
fn a_chunk_after_program_end_is_refused_and_changes_nothing() {
    let mut device = storing_device();
    upload(&mut device, &module_for(2), "upload");
    let refused = module_for(REFUSED_PIN);
    let payload = expect_type(
        &mut device,
        &chunk_frame(0, &refused),
        MessageType::ERROR,
        "chunk after END",
    );
    assert_eq!(
        decode_error_payload(&payload).unwrap().code,
        board_vm_device::ERROR_INVALID_PROGRAM
    );
    expect_type(
        &mut device,
        &run_frame(0, 100),
        MessageType::RUN_REPORT,
        "run",
    );
    assert_eq!(device.hal().opened, [2]);
}

#[test]
fn program_begin_unloads_the_previous_program() {
    let mut device = storing_device();
    upload(&mut device, &module_for(2), "upload");
    let bytes = module_for(3);
    expect_type(
        &mut device,
        &begin_frame(bytes.len() as u32, crc32(&bytes)),
        MessageType::PROGRAM_BEGIN,
        "begin",
    );
    for frame in [run_frame(0, 100), store_frame()] {
        expect_type(&mut device, &frame, MessageType::ERROR, "nothing loaded");
    }
    assert!(device.hal().opened.is_empty());
    assert!(device.hal().stored_modules.is_empty());
}

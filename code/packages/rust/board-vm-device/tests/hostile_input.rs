//! # Faults from above and below the device endpoint
//!
//! `handle_raw_frame` is the board's front door.  These tests throw garbage,
//! damaged, oversized and truncated frames at it, upload programs that must be
//! refused, and break the hardware underneath it.  The recurring requirement is
//! [`common::assert_still_usable`]: after any of that, a well-behaved host can
//! still say HELLO, upload and run.

mod common;

use board_vm_device::{ERROR_INVALID_BYTECODE, ERROR_PAYLOAD_TOO_LARGE};
use board_vm_ir::{FeatureSet, Op, CAP_GPIO_OPEN, CAP_PWM_WRITE, MAX_LOCALS};
use board_vm_protocol::*;
use board_vm_runtime::HalError;
use common::*;

const SEED: u64 = 0xD171_CE00_5EED_0001;

fn all_request_frames() -> Vec<Vec<u8>> {
    let mut frames = vec![
        hello_frame(),
        request(MessageType::CAPS_QUERY, 8, &[]),
        request(MessageType::PING, 9, &[1, 2, 3, 4]),
        request(MessageType::RESET_VM, 10, &[]),
        request(MessageType::STORE_PROGRAM, 11, &[7, 0, 0, 1]),
        request(MessageType::BOOTLOADER_REBOOT, 12, &[]),
    ];
    frames.extend(upload_frames(&blink_module()));
    frames.push(run_frame(1, 100));
    frames.push(run_frame(RUN_FLAG_BACKGROUND_RUN, 100));
    frames.push(stop_frame());
    frames
}

fn mutate(rng: &mut Rng, data: &mut Vec<u8>) {
    let at = rng.below(data.len().max(1));
    match rng.below(5) {
        0 if !data.is_empty() => data[at] ^= 1 << rng.below(8),
        1 => data.insert(at.min(data.len()), rng.next() as u8),
        2 if !data.is_empty() => {
            data.remove(at);
        }
        3 => data.truncate(at),
        _ => {
            let end = (at + 1 + rng.below(16)).min(data.len());
            let copy = data[at.min(end)..end].to_vec();
            data.splice(end..end, copy);
        }
    }
}

/// Replace the trailing CRC so damage reaches the decoders behind it.
fn reseal(data: &mut Vec<u8>) {
    data.truncate(data.len().saturating_sub(2));
    let crc = crc16_ccitt_false(data);
    data.extend_from_slice(&crc.to_le_bytes());
}

/// Hand the frame to the device with output buffers of a random size, often
/// far too small.  Any `Ok` response must still be a decodable frame.
fn throw(device: &mut Device, rng: &mut Rng, raw: &[u8], ctx: &str) {
    let small = rng.below(4) == 0;
    let size = |rng: &mut Rng| if small { rng.below(48) } else { 2048 };
    let (payload_len, frame_len) = (size(rng), size(rng));
    let mut payload = vec![0xA5; payload_len];
    let mut frame = vec![0xA5; frame_len];
    if let Ok(len) = device.handle_raw_frame(raw, &mut payload, &mut frame) {
        decode_frame(&frame[..len]).unwrap_or_else(|e| panic!("{ctx}: bad response {e:?}"));
    }
}

#[test]
fn fuzz_garbage_truncated_and_oversized_frames() {
    let mut rng = Rng(SEED);
    let mut device = device();
    for case in 0..5_000 {
        let len = rng.below(if case % 64 == 0 { 3000 } else { 64 });
        let mut raw: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        if case % 2 == 0 {
            reseal(&mut raw);
        }
        throw(
            &mut device,
            &mut rng,
            &raw,
            &format!("seed {SEED:#x} case {case}"),
        );
    }
    assert_still_usable(&mut device, "after garbage");

    // Every truncation of every legitimate request, plus one huge payload.
    for frame in all_request_frames() {
        for cut in 0..frame.len() {
            throw(&mut device, &mut rng, &frame[..cut], "truncation");
        }
    }
    throw(&mut device, &mut rng, &vec![0x41; 70_000], "huge garbage");
    let huge = request(MessageType::PROGRAM_CHUNK, 3, &vec![0x41; 70_000]);
    throw(&mut device, &mut rng, &huge, "huge chunk");
    assert_still_usable(&mut device, "after truncated and oversized frames");
}

#[test]
fn fuzz_mutated_session_frames_interleaved_with_real_ones() {
    let mut rng = Rng(SEED ^ 1);
    let frames = all_request_frames();
    let mut device = device();
    for case in 0..20_000 {
        let ctx = format!("seed {SEED:#x} mutated case {case}");
        let mut raw = frames[rng.below(frames.len())].clone();
        if rng.below(3) != 0 {
            for _ in 0..=rng.below(3) {
                mutate(&mut rng, &mut raw);
            }
            if rng.below(4) != 0 {
                reseal(&mut raw);
            }
        }
        throw(&mut device, &mut rng, &raw, &ctx);
        if case % 64 == 0 {
            let _ = device.poll_background(rng.next() as u32);
        }
        if case % 4_000 == 3_999 {
            assert_still_usable(&mut device, &ctx);
        }
    }
    assert_still_usable(&mut device, "after mutation storm");
}

#[test]
fn hostile_upload_envelopes_are_refused() {
    let program = blink_module();
    let crc = crc32(&program);
    let len = program.len() as u32;
    let cases: Vec<(&str, Vec<Vec<u8>>)> = vec![
        (
            "total_len over capacity",
            vec![begin_frame(PROGRAM_BYTES as u32 + 1, crc)],
        ),
        ("total_len u32::MAX", vec![begin_frame(u32::MAX, crc)]),
        ("chunk before begin", vec![chunk_frame(0, &program)]),
        ("end before begin", vec![end_frame()]),
        (
            "chunk offset u32::MAX",
            vec![begin_frame(len, crc), chunk_frame(u32::MAX, &program)],
        ),
        (
            "chunk past total",
            vec![begin_frame(4, crc), chunk_frame(0, &program)],
        ),
        (
            "end with missing bytes",
            vec![begin_frame(len, crc), end_frame()],
        ),
        (
            "wrong program crc",
            vec![
                begin_frame(len, crc ^ 1),
                chunk_frame(0, &program),
                end_frame(),
            ],
        ),
        (
            "empty program",
            vec![begin_frame(0, crc32(&[])), end_frame()],
        ),
    ];
    for (name, frames) in cases {
        let mut device = device();
        let (last, setup) = frames.split_last().unwrap();
        for frame in setup {
            send(&mut device, frame).expect(name);
        }
        let payload = expect_type(&mut device, last, MessageType::ERROR, name);
        if name.starts_with("total_len") {
            assert_eq!(
                decode_error_payload(&payload).unwrap().code,
                ERROR_PAYLOAD_TOO_LARGE
            );
        }
        assert_eq!(device.loaded_program_id(), None, "{name}");
        expect_type(&mut device, &run_frame(1, 100), MessageType::ERROR, name);
        assert_eq!(device.hal().calls, 0, "{name}: hardware was touched");
        assert_still_usable(&mut device, name);
    }
}

/// Every module that must not be admitted: PROGRAM_END answers ERROR, RUN
/// answers ERROR, and the board never hears about it.
fn assert_refused<const BITS: u64>(board: FakeBoard<BITS>, name: &str, program: &[u8]) {
    let mut device = device_with(board);
    let frames = upload_frames(program);
    let (end, setup) = frames.split_last().unwrap();
    for frame in setup {
        send(&mut device, frame).expect(name);
    }
    let payload = expect_type(&mut device, end, MessageType::ERROR, name);
    assert_eq!(
        decode_error_payload(&payload).unwrap().code,
        ERROR_INVALID_BYTECODE,
        "{name}"
    );
    assert_eq!(device.loaded_program_id(), None, "{name}");
    for flags in [1, RUN_FLAG_BACKGROUND_RUN] {
        expect_type(
            &mut device,
            &run_frame(flags, 100),
            MessageType::ERROR,
            name,
        );
    }
    assert_eq!(device.poll_background(100), Ok(None), "{name}");
    assert_eq!(device.hal().calls, 0, "{name}: hardware was touched");
}

#[test]
fn invalid_modules_and_unsupported_capabilities_are_refused_before_running() {
    // Each module first opens a pin, so running any prefix of it would show.
    let open = [Op::PushU16(2), Op::PushU8(1), Op::CallU16(CAP_GPIO_OPEN)];
    let with = |tail: &[Op]| {
        let mut ops = open.to_vec();
        ops.extend_from_slice(tail);
        assemble(&ops)
    };
    let good = with(&[Op::Halt]);
    let mut bad_magic = module(0, 8, &good, &[]);
    bad_magic[0] ^= 0xFF;
    let mut trailing = module(0, 8, &good, &[]);
    trailing.push(0);
    let mut unknown_opcode = good.clone();
    unknown_opcode.push(0xEE);

    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("bad magic", bad_magic),
        ("trailing bytes", trailing),
        ("reserved module flags", module(0x80, 8, &good, &[])),
        ("max_stack zero", module(0, 0, &good, &[])),
        ("max_stack over board limit", module(0, 17, &good, &[])),
        ("exceeds declared stack", module(0, 1, &good, &[])),
        ("unknown opcode", module(0, 8, &unknown_opcode, &[])),
        ("truncated operand", module(0, 8, &with(&[])[..4], &[])),
        (
            "static underflow",
            module(0, 8, &with(&[Op::Drop, Op::Drop]), &[]),
        ),
        (
            "local out of range",
            module(0, 8, &with(&[Op::LocalGet(MAX_LOCALS as u8)]), &[]),
        ),
        (
            "jump out of bounds",
            module(0, 8, &with(&[Op::JumpS8(100)]), &[]),
        ),
        (
            "jump before start",
            module(0, 8, &with(&[Op::JumpS8(-100)]), &[]),
        ),
        (
            "jump into an operand",
            module(0, 8, &with(&[Op::JumpS8(-4)]), &[]),
        ),
        (
            "const pool out of bounds",
            module(0, 8, &with(&[Op::PushBytes { offset: 0, len: 4 }]), &[1]),
        ),
        (
            "oversized byte buffer",
            module(
                0,
                8,
                &with(&[Op::PushBytes { offset: 0, len: 33 }]),
                &[0; 33],
            ),
        ),
    ];
    for (name, program) in &cases {
        assert_refused(FakeBoard::<FROM_MODEL>::default(), name, program);
    }
    for (name, id) in [
        ("capability the board lacks", CAP_PWM_WRITE),
        ("unassigned capability id", 0xFFFF),
    ] {
        let program = module(0, 8, &with(&[Op::CallU16(id)]), &[]);
        assert_refused(FakeBoard::<FROM_MODEL>::default(), name, &program);
    }

    // A board with no capabilities at all refuses even blink.
    let bare: FakeBoard<{ FeatureSet::EMPTY.bits() }> = FakeHal::default();
    assert_refused(bare, "board without gpio", &blink_module());
}

/// Random code uploaded with a correct CRC.  Whatever admission decides, the
/// device neither panics nor strands a handle past STOP.
#[test]
fn fuzz_random_programs_through_the_whole_device() {
    let mut rng = Rng(SEED ^ 2);
    let mut device = device();
    let ids = [0x01u16, 0x02, 0x03, 0x04, 0x10, 0x11, 0x20, 0xFFFF];
    let mut admitted = 0;
    for case in 0..3_000 {
        let ctx = format!("seed {SEED:#x} program case {case}");
        let code: Vec<u8> = if case % 2 == 0 {
            (0..rng.below(48)).map(|_| rng.next() as u8).collect()
        } else {
            let mut ops = vec![
                Op::PushU16(rng.below(4) as u16),
                Op::PushU8(1),
                Op::CallU16(CAP_GPIO_OPEN),
            ];
            for _ in 0..rng.below(10) {
                ops.push(match rng.below(9) {
                    0 => Op::Dup,
                    1 => Op::PushTrue,
                    2 => Op::PushU16(rng.below(8) as u16),
                    3 => Op::Drop,
                    4 => Op::Swap,
                    5 => Op::JumpS8(rng.below(9) as i8 - 4),
                    _ => Op::CallU16(ids[rng.below(ids.len())]),
                });
            }
            assemble(&ops)
        };
        let program = module(0, 16, &code, &[]);
        for frame in upload_frames(&program) {
            send(&mut device, &frame).expect(&ctx);
        }
        let effects_before = device.hal().effects;
        let background = rng.below(2) == 0;
        let flags = if background {
            RUN_FLAG_BACKGROUND_RUN
        } else {
            1
        };
        let (kind, _) = send(&mut device, &run_frame(flags, 200)).expect(&ctx);
        if device.loaded_program_id().is_some() {
            admitted += 1;
        } else {
            assert_eq!(kind, MessageType::ERROR, "{ctx}");
            assert_eq!(device.hal().effects, effects_before, "{ctx}");
        }
        for _ in 0..4 {
            let _ = device.poll_background(50);
        }
        expect_type(&mut device, &stop_frame(), MessageType::RUN_REPORT, &ctx);
        assert!(device.hal().open.is_empty(), "{ctx}: leaked handles");
        assert!(!device.is_background_running(), "{ctx}");
    }
    assert!(admitted > 100, "fuzzer admitted only {admitted} programs");
    assert_still_usable(&mut device, "after random programs");
}

#[test]
fn hal_faults_surface_as_error_frames_and_the_device_recovers() {
    let errors = [
        HalError::InvalidPin,
        HalError::UnsupportedMode,
        HalError::ResourceBusy,
        HalError::BoardFault,
    ];
    // Blink makes four HAL calls: open, write, sleep, close.
    for nth in 1..=4 {
        for error in errors {
            for background in [false, true] {
                let ctx = format!("call {nth} {error:?} background {background}");
                let mut device = device();
                upload(&mut device, &blink_module(), &ctx);
                device.hal_mut().fail_at = Some((nth, error));
                if background {
                    let mut reply = send(&mut device, &run_frame(RUN_FLAG_BACKGROUND_RUN, 100))
                        .expect(&ctx)
                        .0;
                    let mut polls = 0;
                    while device.is_background_running() {
                        if device.poll_background(100).is_err() {
                            reply = MessageType::ERROR;
                        }
                        polls += 1;
                        assert!(polls < 100, "{ctx}: background never ended");
                    }
                    // The fault is reported by whichever slice reached it.
                    assert_eq!(reply, MessageType::ERROR, "{ctx}: fault was swallowed");
                } else {
                    expect_type(&mut device, &run_frame(1, 100), MessageType::ERROR, &ctx);
                }
                // The fault released the pin itself, before the host asked
                // (BVM22, "Run-time faults and release"): even when the
                // failing call was blink's own close, the release retried it.
                assert!(
                    device.hal().open.is_empty(),
                    "{ctx}: the fault left a pin driven"
                );
                assert_still_usable(&mut device, &ctx);
            }
        }
    }
}

/// STOP while the pin refuses to close: an error, not a false "Stopped".
#[test]
fn failing_cleanup_is_reported_and_retried() {
    let mut device = device();
    upload(&mut device, &held_pin_module(), "cleanup");
    // The budget pauses the background run inside its loop, after the
    // open, so a handle is held. (A foreground budget stop would end the
    // run and release it at once.)
    expect_type(
        &mut device,
        &run_frame(RUN_FLAG_BACKGROUND_RUN | 1, 3),
        MessageType::RUN_REPORT,
        "budget",
    );
    assert_eq!(device.hal().open.len(), 1);
    // STOP and PROGRAM_BEGIN: a failed release is reported, the fault-stop
    // hook undrives the pins (the fake forgets them), and the runtime keeps
    // its record, so the loaded program must not run.
    for (index, frame) in [stop_frame(), begin_frame(8, 0)].into_iter().enumerate() {
        let next = device.hal().calls + 1;
        device.hal_mut().fail_at = Some((next, HalError::BoardFault));
        expect_type(&mut device, &frame, MessageType::ERROR, "failing close");
        assert_eq!(device.hal().fault_stops, index as u32 + 1);
        assert!(device.runtime().cleanup_pending());
        expect_type(
            &mut device,
            &run_frame(0, 100),
            MessageType::ERROR,
            "quarantine",
        );
    }
    // RESET_VM whose release fails again: the fault-stop hook runs once
    // more, and the runtime forgets the GPIO handle (a pin, which the hook
    // has undriven), so the VM is reset and answered as one.
    let next = device.hal().calls + 1;
    device.hal_mut().fail_at = Some((next, HalError::BoardFault));
    expect_type(
        &mut device,
        &request(MessageType::RESET_VM, 10, &[]),
        MessageType::RESET_VM,
        "reset after a failing close",
    );
    assert_eq!(device.hal().fault_stops, 3);
    assert!(!device.runtime().cleanup_pending());
    assert!(!device.runtime().holds_resources());
    assert_still_usable(&mut device, "after failed cleanup");
}

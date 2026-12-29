//! The virtual board through real frames: what it says it is, what it does,
//! and where it must be no kinder than a board.

mod support;

use board_vm_drivers::emit::{pin_module, PinProgram, UploadCap};
use board_vm_drivers::session::{BoardLink, LinkFailure, Value};
use board_vm_drivers::RunMode;
use board_vm_fake_peripherals::{
    AnalogShape, AnalogSource, FaultKind, FaultPlan, FaultRule, Input, PinDrive, Selector, Timebase,
};
use board_vm_host::{write_blink_module, BlinkProgram, BLINK_MODULE_LEN};
use board_vm_protocol::{
    decode_caps_report_header, decode_error_payload, decode_hello_ack, decode_run_report_header,
    MessageType, RunStatus, RUN_FLAG_BACKGROUND_RUN, RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use board_vm_virtual::{
    Event, ExchangeError, Options, Profile, VirtualBoard, MAX_FRAMES_PER_CALL, MAX_QUEUED_BYTES,
    SLICES_PER_EXCHANGE,
};
use support::*;

fn module(program: PinProgram, pin: u8) -> Vec<u8> {
    pin_module(program, pin, UploadCap::from_board(248, 256))
        .unwrap()
        .bytes
}

/// A loop that lights `pin`, sleeps and puts it out, for ever.
fn blink(pin: u8, ms: u16) -> Vec<u8> {
    let mut out = [0; BLINK_MODULE_LEN];
    let len = write_blink_module(
        BlinkProgram {
            pin,
            high_ms: ms,
            low_ms: ms,
            max_stack: 4,
        },
        &mut out,
    )
    .unwrap();
    out[..len].to_vec()
}

fn refused(result: Result<impl std::fmt::Debug, LinkFailure>) -> u16 {
    match result {
        Err(LinkFailure::Board { code, .. }) => code,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn drive(client: &mut Client, pin: u16) -> PinDrive {
    client.board.bus().drive(pin)
}

fn run_report(reply: &Reply) -> RunStatus {
    assert_eq!(reply.kind, MessageType::RUN_REPORT, "{reply:?}");
    decode_run_report_header(&reply.payload).unwrap().0.status
}

#[test]
fn a_board_says_it_is_the_board() {
    for (name, profile) in Profile::ALL {
        assert_eq!(Profile::from_name(name), Some(profile));
    }
    assert_eq!(Profile::from_name("minima"), None);

    let mut uno = client(Profile::UnoR4Wifi);
    let reply = uno.hello().unwrap();
    let ack = decode_hello_ack(&reply.payload).unwrap();
    assert_eq!(ack.board_name, "arduino-uno-r4-wifi");
    assert_eq!(ack.board_nonce, Options::default().nonce);
    assert_eq!(ack.max_frame_payload, 256);

    for (profile, board) in [
        (Profile::Esp32, board_vm_esp32_id()),
        (Profile::Pico, "raspberry-pi-pico"),
        (Profile::PicoW, "raspberry-pi-pico-w"),
    ] {
        let reply = client(profile).hello().unwrap();
        assert_eq!(decode_hello_ack(&reply.payload).unwrap().board_name, board);
    }
}

fn board_vm_esp32_id() -> &'static str {
    board_vm_esp32::ESP32_DEVKIT_V1.board_id
}

/// The Uno R4 WiFi's capability list does not fit its firmware's 256-byte
/// reply buffer, so the firmware answers `CAPS_QUERY` with a board fault.
/// The virtual board has the same buffer and is no kinder. The ports with
/// shorter lists answer.
#[test]
fn a_caps_query_is_answered_as_the_firmware_answers_it() {
    let mut uno = client(Profile::UnoR4Wifi);
    let reply = uno
        .ask(|h, _, f| h.caps_query_frame(f).unwrap().len)
        .unwrap();
    assert_eq!(reply.kind, MessageType::ERROR);
    let error = decode_error_payload(&reply.payload).unwrap();
    assert_eq!(error.code, 0x0400);
    assert_eq!(error.message, "response too large for the board");

    for profile in [Profile::Esp32, Profile::Pico, Profile::PicoW] {
        let mut board = client(profile);
        let reply = board
            .ask(|h, _, f| h.caps_query_frame(f).unwrap().len)
            .unwrap();
        assert_eq!(reply.kind, MessageType::CAPS_REPORT);
        let (header, mut list) = decode_caps_report_header(&reply.payload).unwrap();
        assert_eq!(header.max_program_bytes, 8192);
        assert_eq!((header.max_stack_values, header.max_handles), (32, 16));
        for _ in 0..header.capability_count {
            let name = list.read_capability_descriptor().unwrap().name;
            assert!(
                ["gpio.", "time.", "program."]
                    .iter()
                    .any(|p| name.starts_with(p)),
                "{name}"
            );
        }
    }
}

/// The rule that makes it a virtual board worth having: values come back.
#[test]
fn values_return() {
    let mut uno = client(Profile::UnoR4Wifi);
    let source = AnalogSource::new(AnalogShape::Constant(40_000), 1);
    uno.board
        .bus()
        .connect(14, Input::Analog(source), FaultPlan::new())
        .unwrap();
    let reply = uno.play(&module(PinProgram::AdcRead, 14), false).unwrap();
    assert_eq!(reply.value, Value::U16(40_000));
    assert_eq!(drive(&mut uno, 14), PinDrive::Undriven);
}

/// The echo of a chunk has to fit the board's 256-byte reply.
#[test]
fn a_249_byte_module_fails_as_on_a_board() {
    for (profile, _) in Profile::ALL.map(|(n, p)| (p, n)) {
        for (len, fits) in [(248, true), (249, false)] {
            let mut board = client(profile);
            let bytes = vec![0; len];
            board
                .ask(|h, p, f| h.program_begin_frame(PROGRAM, &bytes, p, f).unwrap().len)
                .unwrap();
            let reply = board.chunk(0, &bytes);
            let echoed = reply.is_some_and(|r| r.kind == MessageType::PROGRAM_CHUNK);
            assert_eq!(echoed, fits, "{profile:?} {len}");
        }
    }
}

#[test]
fn the_uno_r4_wifi_does_gpio_on_d13_only_as_its_firmware_does() {
    let mut uno = client(Profile::UnoR4Wifi);
    let on = module(PinProgram::GpioDrive(true), 13);
    uno.play(&on, true).unwrap();
    assert_eq!(drive(&mut uno, 13), PinDrive::High);
    // Its firmware does not sample D13: a read is Low whatever it drives.
    assert_eq!(
        uno.events,
        [
            Event::GpioOpen {
                pin: 13,
                mode: board_vm_runtime::GpioMode::Output
            },
            Event::GpioWrite {
                pin: 13,
                high: true
            },
        ]
    );
    uno.reset_vm().unwrap();
    assert_eq!(drive(&mut uno, 13), PinDrive::Undriven);
    assert_eq!(uno.events.last(), Some(&Event::GpioClose { pin: 13 }));

    for other in [
        module(PinProgram::GpioDrive(true), 2),
        module(PinProgram::GpioOpen(board_vm_drivers::plan::Pull::Up), 13),
        module(PinProgram::GpioRead(board_vm_drivers::plan::Pull::Up), 2),
    ] {
        assert_eq!(refused(uno.play(&other, false)), 0x0200);
    }
}

#[test]
fn the_other_boards_read_and_drive_their_pins() {
    use board_vm_drivers::plan::Pull;
    for profile in [Profile::Esp32, Profile::Pico, Profile::PicoW] {
        let mut board = client(profile);
        let read = |board: &mut Client, pull| {
            board
                .play(&module(PinProgram::GpioRead(pull), 4), false)
                .unwrap()
                .value
        };
        assert_eq!(read(&mut board, Pull::Up), Value::Bool(true));
        assert_eq!(read(&mut board, Pull::Down), Value::Bool(false));
        board.board.set_input(4, true).unwrap();
        assert_eq!(read(&mut board, Pull::Down), Value::Bool(true));
        board.board.set_input(4, false).unwrap();
        assert_eq!(read(&mut board, Pull::Up), Value::Bool(false));

        board
            .play(&module(PinProgram::GpioDrive(true), 4), true)
            .unwrap();
        assert_eq!(drive(&mut board, 4), PinDrive::High);
        // The next upload releases it, as on a board.
        board
            .upload(&module(
                PinProgram::GpioRead(board_vm_drivers::plan::Pull::Up),
                5,
            ))
            .unwrap();
        assert_eq!(drive(&mut board, 4), PinDrive::Undriven);
        // Neither port offers a converter.
        assert_eq!(
            refused(board.upload(&module(PinProgram::AdcRead, 4))),
            0x0201
        );
    }
}

#[test]
fn pwm_is_driven_kept_and_released() {
    let mut uno = client(Profile::UnoR4Wifi);
    uno.play(&module(PinProgram::PwmDrive(30_000), 3), true)
        .unwrap();
    assert_eq!(drive(&mut uno, 3), PinDrive::Pwm(30_000));
    uno.reset_vm().unwrap();
    assert_eq!(drive(&mut uno, 3), PinDrive::Undriven);
}

/// The main loop between requests: nothing without a run, then at most one
/// slice a turn, each of which sleeps at most once (BVM22).
#[test]
fn the_main_loop_moves_a_background_run_and_nothing_else() {
    let nothing = (Vec::new(), 0);
    for (name, profile) in Profile::ALL {
        let mut client = client(profile);
        assert_eq!(
            client.board.main_loop(SLICES_PER_EXCHANGE),
            nothing,
            "{name}"
        );
        client.upload(&blink(13, 250)).unwrap();
        client.run_with(RUN_FLAG_BACKGROUND_RUN, 1).unwrap();
        assert_eq!(client.board.main_loop(0), nothing, "{name}");

        let (events, dropped) = client.board.main_loop(SLICES_PER_EXCHANGE);
        let sleeps = events.iter().filter(|e| **e == Event::SleepMs(250)).count();
        assert_eq!(dropped, 0, "{name}");
        assert!(
            (2..=SLICES_PER_EXCHANGE as usize).contains(&sleeps),
            "{name}: {events:?}"
        );
    }

    // A board whose loop does not poll leaves a run where RUN left it.
    let options = Options {
        polls_between_frames: false,
        ..Options::default()
    };
    let mut still = client_with(Profile::Esp32, options);
    still.upload(&blink(13, 250)).unwrap();
    still.run_with(RUN_FLAG_BACKGROUND_RUN, 1).unwrap();
    assert_eq!(still.board.main_loop(SLICES_PER_EXCHANGE), nothing);
    // The control: the run is there, and a poll asked for moves it.
    assert!(still.board.poll(1).unwrap().report.unwrap().is_some());

    // A board that admits no instructions refuses the slice and does nothing.
    let options = Options {
        max_budget: 0,
        ..Options::default()
    };
    let mut none = client_with(Profile::Esp32, options);
    assert_eq!(none.board.main_loop(SLICES_PER_EXCHANGE), nothing);
}

/// Sleeping on the board moves the host's clock, and the host's moves the
/// board's.
#[test]
fn there_is_one_clock() {
    let mut uno = client(Profile::UnoR4Wifi);
    uno.upload(&blink(13, 250)).unwrap();
    let reply = uno.run_with(RUN_FLAG_BACKGROUND_RUN, 1).unwrap();
    assert_eq!(run_report(&reply), RunStatus::Running);
    let before = uno.clock.now_us();
    let mut sleeps = 0;
    for _ in 0..4 {
        let poll = uno.board.poll(1).unwrap();
        assert!(poll.report.unwrap().is_some());
        sleeps += poll
            .events
            .iter()
            .filter(|e| **e == Event::SleepMs(250))
            .count();
    }
    assert!(sleeps > 0);
    assert_eq!(uno.clock.now_us() - before, sleeps as u64 * 250_000);

    uno.clock.elapse_us(5_000_000);
    let reply = uno.ask(|h, _, f| h.stop_frame(f).unwrap().len).unwrap();
    let report = decode_run_report_header(&reply.payload).unwrap().0;
    assert!(u64::from(report.elapsed_ms) >= 5_000, "{report:?}");
}

#[test]
fn a_restart_releases_forgets_and_restarts_the_clock() {
    let mut uno = client(Profile::UnoR4Wifi);
    uno.play(&module(PinProgram::GpioDrive(true), 13), true)
        .unwrap();
    uno.clock.elapse_us(9_000_000);
    uno.board.restart();
    assert_eq!(drive(&mut uno, 13), PinDrive::Undriven);
    assert_eq!(uno.board.bus().boot_us(), uno.clock.now_us());
    // The program is gone with the RAM.
    assert_eq!(refused(uno.run(100, RunMode::Release)), 0x0200);
    let report = uno.play(&module(PinProgram::GpioDrive(true), 13), false);
    assert!(report.is_ok());
}

/// A reset that comes while nothing is happening is seen at the next frame,
/// and one in the middle of a run takes the reply with it.
#[test]
fn a_reset_loses_the_reply_and_the_program() {
    let mut uno = client(Profile::UnoR4Wifi);
    uno.play(&module(PinProgram::GpioDrive(true), 13), true)
        .unwrap();
    let due = uno.clock.now_us() + 1000;
    uno.board.bus().schedule_board_reset(due);
    uno.clock.elapse_us(2000);
    assert_eq!(refused(uno.run(100, RunMode::Release)), 0x0200);
    assert_eq!(drive(&mut uno, 13), PinDrive::Undriven);

    // During a sleep.
    uno.upload(&blink(13, 100)).unwrap();
    let due = uno.clock.now_us() + 150_000;
    uno.board.bus().schedule_board_reset(due);
    let reply = uno.run_with(RUN_FLAG_RESET_VM_BEFORE_RUN, 1_000);
    assert_eq!(reply, None);
    assert_eq!(drive(&mut uno, 13), PinDrive::Undriven);
    assert!(uno.hello().is_some());
    assert_eq!(refused(uno.run(100, RunMode::Release)), 0x0200);
}

/// The firmware's ADC poll is bounded: a stuck pin fails the read and the
/// board goes on.
#[test]
fn a_stuck_adc_pin_is_an_ordinary_failure() {
    let mut uno = client(Profile::UnoR4Wifi);
    let stuck = FaultPlan::new().with(FaultRule::forever(
        Selector::Any,
        0,
        FaultKind::StuckBus {
            release_after_pulses: None,
        },
    ));
    uno.board.bus().set_pin_faults(14, stuck).unwrap();
    assert_eq!(
        refused(uno.play(&module(PinProgram::AdcRead, 14), false)),
        0x0200
    );
    assert!(!uno.board.is_hung());
    assert!(uno.hello().is_some());
}

/// The budgets one call admits are summed: once they reach the limit, the
/// rest of the frames wait for the next call.
#[test]
fn the_budgets_of_one_call_are_summed() {
    let options = Options {
        max_budget: 100,
        ..Options::default()
    };
    let mut uno = client_with(Profile::UnoR4Wifi, options);
    uno.upload(&blink(13, 1)).unwrap();
    let mut host = board_vm_host::HostSession::new();
    let mut runs = Vec::new();
    for _ in 0..3 {
        let (mut payload, mut frame) = ([0; 512], [0; 512]);
        let len = host
            .run_frame(PROGRAM, 0, 60, 0, &mut payload, &mut frame)
            .unwrap()
            .len;
        runs.extend(wire(&frame[..len]));
    }
    let first = uno.board.exchange(&runs).unwrap();
    assert_eq!(first.reply.iter().filter(|&&b| b == 0).count(), 2);
    assert_eq!(first.pending, runs.len() / 3);
    let second = uno.board.exchange(&[]).unwrap();
    assert_eq!(second.reply.iter().filter(|&&b| b == 0).count(), 1);
    assert_eq!(second.pending, 0);
}

#[test]
fn one_call_is_bounded() {
    let options = Options {
        max_budget: 100,
        max_events: 3,
        ..Options::default()
    };
    let mut uno = client_with(Profile::UnoR4Wifi, options);
    uno.upload(&blink(13, 1)).unwrap();
    assert_eq!(uno.run_with(0, 101), None, "over the budget: no reply");
    assert_eq!(
        uno.board.poll(101).unwrap_err(),
        ExchangeError::BudgetTooLarge
    );

    // Events past the cap are counted, not kept.
    let (mut payload, mut frame) = ([0; 512], [0; 512]);
    let len = board_vm_host::HostSession::new()
        .run_frame(PROGRAM, 0, 100, 0, &mut payload, &mut frame)
        .unwrap()
        .len;
    let outcome = uno.board.exchange(&wire(&frame[..len])).unwrap();
    assert_eq!(outcome.events.len(), 3);
    assert!(outcome.dropped_events > 0);

    // One call serves so many frames; the rest wait.
    let mut board = client(Profile::UnoR4Wifi);
    let len = board_vm_host::HostSession::new()
        .ping_frame(&mut frame)
        .unwrap()
        .len;
    let many = wire(&frame[..len]).repeat(MAX_FRAMES_PER_CALL + 3);
    let first = board.board.exchange(&many).unwrap();
    assert!(first.pending > 0);
    assert_eq!(board.board.exchange(&[]).unwrap().pending, 0);

    let flood = vec![1; MAX_QUEUED_BYTES + 1];
    assert_eq!(
        board.board.exchange(&flood).unwrap_err(),
        ExchangeError::InputOverflow
    );
    // A damaged frame is answered with an error, as the firmware answers it.
    let junk = board.board.exchange(&[1, 2, 3, 0]).unwrap();
    assert!(!junk.reply.is_empty());
}

#[test]
fn a_board_can_cross_threads() {
    fn send<T: Send>() {}
    send::<VirtualBoard>();
}

#[test]
fn an_oversize_frame_is_counted_and_the_next_one_is_served() {
    let mut uno = client(Profile::UnoR4Wifi);
    let mut bytes = vec![1; 1100];
    bytes.push(0);
    let outcome = uno.board.exchange(&bytes).unwrap();
    assert_eq!(outcome.stream_errors, 1);
    let rest = uno.board.exchange(&[]).unwrap();
    assert_eq!(rest.pending, 0);
    assert!(uno.hello().is_some());
}

/// A reset during a background slice ends the run with the board.
#[test]
fn a_reset_during_a_poll_ends_the_background_run() {
    let mut uno = client(Profile::UnoR4Wifi);
    uno.upload(&blink(13, 100)).unwrap();
    uno.run_with(RUN_FLAG_BACKGROUND_RUN, 1).unwrap();
    let due = uno.clock.now_us() + 150_000;
    uno.board.bus().schedule_board_reset(due);
    for _ in 0..40 {
        let report = uno.board.poll(1).unwrap().report.unwrap();
        // The slice the reset lands in, and all after it, report nothing:
        // there is no board left to have run them.
        if uno.clock.now_us() >= due {
            assert_eq!(report, None);
        } else {
            assert_eq!(report.unwrap().status, RunStatus::Running);
        }
    }
    assert!(uno.clock.now_us() >= due);
    assert_eq!(uno.board.poll(1).unwrap().report.unwrap(), None);
    assert_eq!(drive(&mut uno, 13), PinDrive::Undriven);
    // A reset that came due between polls is seen by the next one.
    uno.upload(&blink(13, 100)).unwrap();
    uno.run_with(RUN_FLAG_BACKGROUND_RUN, 1).unwrap();
    let due = uno.clock.now_us() + 1;
    uno.board.bus().schedule_board_reset(due);
    uno.clock.elapse_us(10);
    assert_eq!(uno.board.poll(1).unwrap().report.unwrap(), None);
}

#[test]
fn options_beyond_their_ceilings_are_clamped() {
    let options = Options {
        max_budget: u32::MAX,
        max_events: usize::MAX,
        ..Options::default()
    };
    let mut uno = client_with(Profile::UnoR4Wifi, options);
    assert_eq!(uno.board.profile(), Profile::UnoR4Wifi);
    assert_eq!(
        uno.board
            .poll(board_vm_virtual::MAX_BUDGET_CEILING + 1)
            .unwrap_err(),
        ExchangeError::BudgetTooLarge
    );
    assert!(uno.board.poll(board_vm_virtual::MAX_BUDGET_CEILING).is_ok());
}

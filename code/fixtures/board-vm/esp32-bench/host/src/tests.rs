//! Unit tests for the host's link, sync and collection logic, against the
//! fake board. Each fault test checks that the fault is injected, that the
//! host handles it as documented, and that it recovers or fails cleanly
//! (never hangs: the fake clock makes every timeout finite and instant).

use std::rc::Rc;
use std::time::Duration;

use crate::bench::{collect, live_iterate, Target};
use crate::fake::{FakeBoard, FakeClock, Faults, FAKE_PATH};
use crate::link::{
    ask_boot, chunk_intact, fnv1a, reset_and_sync, resolve, seal, Clock, LineSettings, Link,
    SerialPorts,
};
use crate::recording::{run_reference, Event};
use crate::workloads;

const USB: &str = "usb:2e8a:000a";

fn target() -> Target {
    Target {
        name: "fake".into(),
        line: LineSettings {
            baud: 115_200,
            dtr: true,
            rts: true,
        },
    }
}

fn board(mode: &'static str, wl: &'static str, faults: Faults) -> (Rc<FakeClock>, FakeBoard) {
    let clock = Rc::new(FakeClock::default());
    let module = workloads::by_name(wl).unwrap().unwrap();
    let board = FakeBoard::new(clock.clone(), mode, wl, module).with_faults(faults);
    (clock, board)
}

/// Split a collect log back into the board's text chunks (each ends with
/// its "#SUM" line); host lines ("#HOST...") are not part of any chunk.
fn chunks(log: &str) -> Vec<String> {
    let (mut out, mut current) = (Vec::new(), String::new());
    for line in log.lines() {
        if line.starts_with("#HOST") {
            continue;
        }
        current.push_str(line);
        current.push('\n');
        if line.starts_with("#SUM ") {
            out.push(std::mem::take(&mut current));
        }
    }
    out
}

/// The trace chunks of a log, as (intact, events).
fn trials(log: &str) -> Vec<(bool, Vec<Event>)> {
    chunks(log)
        .into_iter()
        .filter(|c| c.starts_with("#BVMTRACE"))
        .map(|c| {
            let events = c
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    if f.len() != 5 {
                        return None;
                    }
                    Some((f[0].parse().ok()?, f[1].parse().ok()?, f[2].parse().ok()?))
                })
                .collect();
            (chunk_intact(c.as_bytes()), events)
        })
        .collect()
}

fn intact_and_correct(log: &str, want: &[(u8, u16, u16)]) -> bool {
    trials(log).iter().all(|(ok, events)| *ok && events == want)
}

fn mix() -> Vec<(u8, u16, u16)> {
    run_reference(&workloads::mix().unwrap()).unwrap().0
}

fn toggle() -> Vec<(u8, u16, u16)> {
    run_reference(&workloads::toggle().unwrap()).unwrap().0
}

// ----- The happy paths ------------------------------------------------------

#[test]
fn text_mode_collect_returns_every_trial_intact_with_the_reference_trace() {
    let (clock, board) = board("native", "mix", Faults::default());
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "native", "mix", 3).unwrap();
    let ret = run_reference(&workloads::mix().unwrap()).unwrap().1;
    assert_eq!(trials(&log).len(), 3);
    assert!(intact_and_correct(&log, &mix()));
    assert!(log.contains(&format!("kind={} value={}", ret.0, ret.1)));
    assert!(log.contains("#BVMDONE"));
    assert_eq!(board.resets(), 1, "collect resets the board exactly once");
}

#[test]
fn live_collect_runs_the_real_vm_through_the_protocol() {
    let (clock, board) = board("live", "mix", Faults::default());
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "live", "mix", 2).unwrap();
    let ret = run_reference(&workloads::mix().unwrap()).unwrap().1;
    assert_eq!(trials(&log).len(), 2);
    assert!(intact_and_correct(&log, &mix()));
    assert_eq!(
        log.matches(&format!("kind={} value={}", ret.0, ret.1))
            .count(),
        2
    );
}

#[test]
fn live_iterate_checks_each_edited_program() {
    let (clock, board) = board("live", "mix", Faults::default());
    let csv = live_iterate(&board, &*clock, &target(), FAKE_PATH, 3).unwrap();
    let rows: Vec<&str> = csv.lines().skip(1).collect();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.ends_with(",true")), "{csv}");
}

#[test]
fn a_frame_starting_with_hash_is_not_mistaken_for_a_command() {
    // A COBS code byte of 0x23 ('#') at a frame boundary is followed by the
    // protocol version 0x01; the board must treat it as a frame.
    let (clock, board) = board("live", "toggle", Faults::default());
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "live", "toggle", 1).unwrap();
    assert!(intact_and_correct(&log, &toggle()));
}

// ----- Chunk integrity ------------------------------------------------------

#[test]
fn fnv1a_matches_the_published_test_vectors() {
    assert_eq!(fnv1a(b""), 0x811c_9dc5);
    assert_eq!(fnv1a(b"a"), 0xe40c_292c);
    assert_eq!(fnv1a(b"foobar"), 0xbf9c_f968);
}

#[test]
fn chunk_intact_accepts_only_an_exact_seal() {
    let sealed = seal(b"#BVMTRACE x\n1 2 3 4 5\n");
    assert!(chunk_intact(&sealed));
    for i in 0..sealed.len() {
        let mut flipped = sealed.clone();
        flipped[i] ^= 0x01;
        assert!(!chunk_intact(&flipped), "flip at {i} went unnoticed");
        let mut dropped = sealed.clone();
        dropped.remove(i);
        assert!(!chunk_intact(&dropped), "drop at {i} went unnoticed");
    }
    assert!(!chunk_intact(b"#BVMTRACE x\n"), "no trailer");
    assert!(!chunk_intact(b"#BVMTRACE x\n#SUM nope\n"), "bad number");
    assert!(!chunk_intact(b""), "empty");
}

// ----- Faults on what the board sends --------------------------------------

/// Run a text-mode collect with one byte fault at each position in the
/// first trial's chunk, and check each is harmless or caught. "Caught"
/// means the analysis can see it: a chunk that fails its sum, or fewer
/// trials than requested. An intact chunk must always be correct.
fn sweep_byte_fault(make: impl Fn(usize) -> Faults) {
    // Bytes the board sends after "#R": its #BVMRESET chunk, the #BVMBOOT
    // answer, then the trials. The log holds all but the #BVMRESET chunk.
    let reset_chunk = seal(b"#BVMRESET board=fake mode=native\n").len() + 1;
    let (clock, board0) = board("native", "mix", Faults::default());
    let clean = collect(&board0, &*clock, &target(), FAKE_PATH, "native", "mix", 2).unwrap();
    let all = chunks(&clean);
    let first_trial_start = reset_chunk + all[0].len() + 1;
    let first_trial_len = all[1].len() + 1;
    let mut caught = 0;
    // Every byte near the chunk's edges (header, trailer, delimiter), every
    // fifth in the middle, where all event lines look alike.
    let end = first_trial_start + first_trial_len;
    let positions = (first_trial_start..end).filter(|&at| {
        at < first_trial_start + 256 || at + 96 >= end || (at - first_trial_start).is_multiple_of(5)
    });
    let mut tried = 0;
    for at in positions {
        tried += 1;
        let (clock, board) = board("native", "mix", make(at));
        match collect(&board, &*clock, &target(), FAKE_PATH, "native", "mix", 2) {
            Ok(log) => {
                let got = trials(&log);
                for (ok, events) in &got {
                    assert!(
                        !ok || *events == mix(),
                        "corruption at byte {at} passed as intact"
                    );
                }
                // Either the fault reaches the analysis (a corrupt or a
                // missing trial), or it did no harm at all: a dropped or
                // doubled delimiter only merges or splits chunks.
                let visible = got.len() < 2 || got.iter().any(|(ok, _)| !ok);
                let harmless = got.len() == 2 && got.iter().all(|(ok, _)| *ok);
                assert!(visible || harmless, "fault at byte {at} was invisible");
                caught += visible as usize;
            }
            // A fault that fails the run is fine as long as it fails, not hangs.
            Err(_) => assert!(clock.now() < Duration::from_secs(120), "byte {at} hung"),
        }
    }
    assert!(caught * 2 > tried, "most faults should reach the analysis");
}

#[test]
fn every_dropped_byte_in_a_trace_is_caught_by_its_sum() {
    sweep_byte_fault(|at| Faults {
        drop_sent_byte: Some(at),
        ..Faults::default()
    });
}

#[test]
fn every_flipped_byte_in_a_trace_is_caught_by_its_sum() {
    sweep_byte_fault(|at| Faults {
        flip_sent_byte: Some(at),
        ..Faults::default()
    });
}

#[test]
fn every_duplicated_byte_in_a_trace_is_caught_by_its_sum() {
    sweep_byte_fault(|at| Faults {
        duplicate_sent_byte: Some(at),
        ..Faults::default()
    });
}

#[test]
fn a_lost_delimiter_merges_two_chunks_that_still_verify() {
    // Chunks after reset: 0 #BVMRESET, 1 #BVMBOOT, 2 first trial.
    let faults = Faults {
        drop_delimiter_of_chunk: Some(2),
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 3).unwrap();
    assert_eq!(trials(&log).len(), 3);
    assert!(intact_and_correct(&log, &toggle()));
}

#[test]
fn a_byte_at_a_time_link_is_slow_but_correct() {
    let faults = Faults {
        trickle: true,
        ..Faults::default()
    };
    let (clock, board) = board("live", "toggle", faults);
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "live", "toggle", 2).unwrap();
    assert!(intact_and_correct(&log, &toggle()));
}

#[test]
fn endless_garbage_is_bounded_not_buffered_forever() {
    let faults = Faults {
        endless_garbage: true,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let io = board.open(FAKE_PATH, target().line).unwrap();
    let mut link = Link::new(io, &*clock);
    let err = link.next_chunk().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn a_line_of_zeros_cannot_hold_a_text_wait_or_a_frame_exchange_forever() {
    use board_vm_client::RawFrameTransport;
    let faults = Faults {
        endless_empty_chunks: true,
        ..Faults::default()
    };
    let (clock, board) = board("live", "toggle", faults);
    let io = board.open(FAKE_PATH, target().line).unwrap();
    let mut link = Link::new(io, &*clock);
    link.timeout = Duration::from_secs(2);
    let err = link.next_text().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    let start = clock.now();
    let mut out = [0u8; 64];
    assert!(link.exchange_raw_frame(&[1, 2, 3], &mut out).is_err());
    assert!(
        clock.now() - start < Duration::from_secs(5),
        "{:?}",
        clock.now()
    );
}

#[test]
fn a_corrupted_response_frame_fails_the_exchange_cleanly_then_recovers() {
    let faults = Faults {
        corrupt_response_frame: true,
        ..Faults::default()
    };
    let (clock, board) = board("live", "mix", faults);
    assert!(collect(&board, &*clock, &target(), FAKE_PATH, "live", "mix", 1).is_err());
    assert!(
        clock.now() < Duration::from_secs(120),
        "failed by timeout bound, not a hang"
    );
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "live", "mix", 1).unwrap();
    assert!(intact_and_correct(&log, &mix()), "a fresh collect recovers");
}

// ----- Faults on the host's side of the link -------------------------------

#[test]
fn a_failed_host_write_fails_cleanly_then_recovers() {
    // Byte 3 is inside the first command after "#R\n": the "#I" retry
    // loop rides over it. A later failure lands in the upload frame.
    for at in [3, 12, 40, 90] {
        let faults = Faults {
            fail_host_write_at: Some(at),
            ..Faults::default()
        };
        let (clock, board) = board("live", "mix", faults);
        let first = collect(&board, &*clock, &target(), FAKE_PATH, "live", "mix", 1);
        assert!(
            clock.now() < Duration::from_secs(120),
            "write fault at {at} hung"
        );
        if let Ok(log) = &first {
            assert!(intact_and_correct(log, &mix()), "write fault at {at}");
        }
        let log = collect(&board, &*clock, &target(), FAKE_PATH, "live", "mix", 1).unwrap();
        assert!(
            intact_and_correct(&log, &mix()),
            "no recovery after write fault at {at}"
        );
    }
}

// ----- The board and its USB port misbehaving -------------------------------

#[test]
fn sync_survives_boot_noise_ignored_requests_and_a_vanishing_port() {
    let faults = Faults {
        boot_noise: true,
        ignore_info: 3,
        vanish_after_reset: Duration::from_secs(4),
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let (_, boot) = reset_and_sync(&board, &*clock, USB, target().line).unwrap();
    assert!(boot.starts_with(b"#BVMBOOT board=fake mode=native"));
    assert!(
        clock.now() >= Duration::from_secs(4),
        "waited for the port to return"
    );
}

#[test]
fn sync_fails_cleanly_when_the_board_never_answers() {
    let faults = Faults {
        mute: true,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let err = reset_and_sync(&board, &*clock, FAKE_PATH, target().line)
        .err()
        .unwrap();
    assert!(err.to_string().contains("did not answer"), "{err}");
    assert!(clock.now() < Duration::from_secs(60), "bounded wait");
}

#[test]
fn a_damaged_boot_chunk_is_never_used_and_the_host_asks_again() {
    // The boot chunk follows the #BVMRESET chunk; flip a digit-bearing byte
    // in it. The host must skip it, ask "#I" again, and log only an intact
    // boot chunk, because cpu_hz in it scales every timing.
    let reset_chunk = seal(b"#BVMRESET board=fake mode=native\n").len() + 1;
    let faults = Faults {
        flip_sent_byte: Some(reset_chunk + 40),
        ..Faults::default()
    };
    let (clock, board) = board("native", "mix", faults);
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "native", "mix", 1).unwrap();
    let boots: Vec<_> = chunks(&log)
        .into_iter()
        .filter(|c| c.starts_with("#BVMBOOT"))
        .collect();
    assert_eq!(boots.len(), 1, "{log}");
    assert!(chunk_intact(boots[0].as_bytes()), "{}", boots[0]);
    assert!(intact_and_correct(&log, &mix()));
}

#[test]
fn a_board_line_posing_as_a_host_line_ends_the_collection() {
    for mode in ["native", "live"] {
        let faults = Faults {
            host_lookalike_in_trace: true,
            ..Faults::default()
        };
        let (clock, board) = board(mode, "toggle", faults);
        let err = collect(&board, &*clock, &target(), FAKE_PATH, mode, "toggle", 2)
            .err()
            .unwrap();
        assert!(
            err.to_string().contains("looks like one of the host's"),
            "{mode}: {err}"
        );
    }
}

#[test]
fn a_board_that_never_stops_talking_fails_at_the_deadline() {
    let faults = Faults {
        chatty_after_trials: true,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let err = collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 2)
        .err()
        .unwrap();
    assert!(err.to_string().contains("deadline"), "{err}");
    // 60 s + 10 s per trial, plus the sync before it started.
    assert!(clock.now() < Duration::from_secs(200), "{:?}", clock.now());
}

#[test]
fn a_board_that_talks_but_never_boots_fails_at_the_sync_deadline() {
    let faults = Faults {
        chatty_from_boot: true,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let err = collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 1)
        .err()
        .unwrap();
    assert!(err.to_string().contains("did not answer #I"), "{err}");
    // 1.5 s after the reset, then 20 s to answer, then at most one chunk.
    assert!(clock.now() < Duration::from_secs(30), "{:?}", clock.now());
}

#[test]
fn collect_refuses_a_board_running_another_build() {
    let (clock, board) = board("embedded", "mix", Faults::default());
    let err = collect(&board, &*clock, &target(), FAKE_PATH, "native", "mix", 1)
        .err()
        .unwrap();
    assert!(err.to_string().contains("different build"), "{err}");
}

#[test]
fn a_reboot_in_the_middle_of_trials_fails_at_once_then_recovers() {
    let faults = Faults {
        reset_after_trials: Some(2),
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let err = collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 5)
        .err()
        .unwrap();
    assert!(err.to_string().contains("restarted"), "{err}");
    assert!(
        clock.now() < Duration::from_secs(10),
        "noticed by #BVMRESET, not a timeout"
    );
    let log = collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 5).unwrap();
    assert_eq!(trials(&log).len(), 5);
    assert!(intact_and_correct(&log, &toggle()));
}

#[test]
fn a_port_that_vanishes_mid_exchange_fails_cleanly_then_recovers() {
    let faults = Faults {
        vanish_on_run_frame: true,
        ..Faults::default()
    };
    let (clock, board) = board("live", "mix", faults);
    assert!(collect(&board, &*clock, &target(), USB, "live", "mix", 1).is_err());
    assert!(clock.now() < Duration::from_secs(120));
    let log = collect(&board, &*clock, &target(), USB, "live", "mix", 1).unwrap();
    assert!(intact_and_correct(&log, &mix()));
}

#[test]
fn resolve_waits_for_a_usb_port_to_appear() {
    let faults = Faults {
        vanish_after_reset: Duration::from_secs(2),
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let mut io = board.open(FAKE_PATH, target().line).unwrap();
    io.write_all(b"#R\n").unwrap();
    assert!(resolve(&board, &*clock, USB, Duration::ZERO).is_err());
    assert_eq!(
        resolve(&board, &*clock, USB, Duration::from_secs(5)).unwrap(),
        FAKE_PATH
    );
    assert!(resolve(&board, &*clock, "usb:2e8a:ffff", Duration::from_secs(1)).is_err());
    assert!(resolve(&board, &*clock, "usb:zz:1", Duration::ZERO).is_err());
    assert_eq!(
        resolve(&board, &*clock, "/dev/anything", Duration::ZERO).unwrap(),
        "/dev/anything"
    );
}

// BVM21: `info` reads a running board's boot chunk without resetting it.
#[test]
fn ask_boot_reads_the_facts_without_a_reset() {
    let (clock, board) = board("native", "toggle", Faults::default());
    // Run trials first: the facts asked for afterwards come from the same
    // boot, and no #BVMRESET chunk appears (no reset was sent).
    collect(&board, &*clock, &target(), FAKE_PATH, "native", "toggle", 2).unwrap();
    let boot = ask_boot(&board, &*clock, FAKE_PATH, target().line).unwrap();
    assert!(boot.starts_with(b"#BVMBOOT") && chunk_intact(&boot));
    assert!(String::from_utf8_lossy(&boot).contains("mode=native "));
}

#[test]
fn ask_boot_asks_again_while_the_board_ignores_it() {
    let faults = Faults {
        ignore_info: 3,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let boot = ask_boot(&board, &*clock, FAKE_PATH, target().line).unwrap();
    assert!(boot.starts_with(b"#BVMBOOT"));
}

#[test]
fn ask_boot_fails_on_a_silent_board() {
    let faults = Faults {
        mute: true,
        ..Faults::default()
    };
    let (clock, board) = board("native", "toggle", faults);
    let err = ask_boot(&board, &*clock, FAKE_PATH, target().line).unwrap_err();
    assert!(err.to_string().contains("#I"), "{err}");
    assert!(clock.now() < Duration::from_secs(20), "{:?}", clock.now());
}

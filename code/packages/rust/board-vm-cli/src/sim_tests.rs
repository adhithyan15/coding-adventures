//! `sim://` through the real client: endpoints, events and the run going on.

use super::*;
use crate::{DEFAULT_HOST_NONCE, DEFAULT_PROGRAM_ID};
use board_vm_client::BoardVmClient;
use std::io;

type Client = BoardVmClient<SimTransport<Vec<u8>>, 512, 768, 768>;

fn open(endpoint: &str) -> SimTransport<Vec<u8>> {
    SimTransport::new(SimLink::open(endpoint).unwrap(), Vec::new())
}

fn uploaded(endpoint: &str) -> Client {
    let mut client = BoardVmClient::new(open(endpoint));
    client.hello(DEFAULT_HOST_NONCE).unwrap();
    crate::upload_blink(&mut client, DEFAULT_PROGRAM_ID).unwrap();
    client
}

fn text(client: &Client) -> &str {
    std::str::from_utf8(&client.transport().log).unwrap()
}

#[test]
fn recognises_only_the_sim_scheme() {
    assert!(is_sim_endpoint("sim://"));
    assert!(is_sim_endpoint("sim://uno-r4-wifi"));
    assert!(!is_sim_endpoint("tcp://127.0.0.1:1"));
    assert!(!is_sim_endpoint("sim:"));
}

#[test]
fn an_endpoint_names_a_profile_or_carries_a_scenario_and_says_which_counts() {
    let label = |endpoint| SimLink::open(endpoint).map(|link| link.label());
    for (endpoint, name, standing) in [
        ("sim://", "esp32", "unqualified profile"),
        ("sim://uno-r4-wifi", "uno-r4-wifi", "mirrors a firmware"),
        ("sim://pico", "pico", "unqualified profile"),
        ("sim://pico-w", "pico-w", "unqualified profile"),
        (
            "sim://board esp32\ngpio 4 button",
            "esp32",
            "unqualified profile",
        ),
    ] {
        let label = label(endpoint).unwrap();
        assert!(
            label.starts_with(&format!("sim://{name} ({standing};")),
            "{label}"
        );
    }
    // Neither a path nor an unknown name is anything.
    for refused in [
        "sim://loopback",
        "sim:///etc/passwd",
        "sim://./board.scenario",
        "sim://board mega",
        "tcp://1",
    ] {
        assert!(label(refused).is_err(), "{refused}");
    }
}

#[test]
fn a_background_run_is_answered_at_once_and_then_goes_on() {
    let mut client = uploaded("sim://");
    let run = client
        .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
        .unwrap();
    assert_eq!(run.status, RunStatus::Running);
    let stop = client.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    let log = text(&client);
    for expected in ["[sim] D13 open Output", "[sim] D13 HIGH", "[sim] D13 close"] {
        assert!(log.contains(expected), "{log}");
    }
    assert!(log.find("D13 HIGH") < log.find("D13 close"));
}

#[test]
fn a_flood_of_events_is_cut_and_counted() {
    let mut client = uploaded("sim://");
    client
        .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 1_000, 0)
        .unwrap();
    let log = text(&client);
    assert_eq!(log.lines().count(), MAX_LINES_PER_EXCHANGE + 1);
    assert!(log.contains("events hidden"), "{log}");
}

#[test]
fn activity_is_bounded_and_says_what_it_lost() {
    let mut activity = Activity::default();
    activity.take(vec![Event::SleepMs(1); MAX_EVENTS - 1], 0);
    activity.take(vec![Event::SleepMs(1); 3], 4);
    assert_eq!(activity.events.len(), MAX_EVENTS);
    assert_eq!(activity.dropped, 6);
    let mut sim = open("sim://");
    sim.report(&Activity {
        events: vec![
            Event::GpioOpen {
                pin: 2,
                mode: GpioMode::Input,
            },
            Event::GpioOpen {
                pin: 3,
                mode: GpioMode::InputPullup,
            },
            Event::GpioOpen {
                pin: 4,
                mode: GpioMode::InputPulldown,
            },
            Event::GpioRead { pin: 2, high: true },
        ],
        dropped: 2,
    });
    assert_eq!(
        std::str::from_utf8(&sim.log).unwrap(),
        "[sim] D2 open Input\n[sim] D3 open InputPullup\n[sim] D4 open InputPulldown\n\
         [sim] D2 read\n[sim] ... 2 events dropped\n"
    );
}

#[test]
fn a_board_that_does_not_answer_is_a_link_failure() {
    // A budget over the simulator's ceiling gets silence.
    let mut client = uploaded("sim://");
    assert!(client.run(DEFAULT_PROGRAM_ID, 0, u32::MAX, 0).is_err());

    let mut sim = open("sim://");
    let mut out = [0; 768];
    // A frame the board cannot read is answered with an error frame.
    let len = sim.exchange_raw_frame(&[0xFF; 9], &mut out).unwrap();
    assert_eq!(
        decode_frame(&out[..len]).unwrap().message_type,
        MessageType::ERROR
    );
    // And one too big for the reply buffer says so.
    assert_eq!(
        sim.exchange_raw_frame(&[0xFF; 9], &mut []),
        Err(TransportError::ResponseTooLarge)
    );
}

struct Broken;

impl io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("closed"))
    }
}

#[test]
fn a_closed_log_changes_nothing() {
    let mut client: BoardVmClient<SimTransport<Broken>, 512, 768, 768> =
        BoardVmClient::new(SimTransport::new(SimLink::open("sim://").unwrap(), Broken));
    client.hello(DEFAULT_HOST_NONCE).unwrap();
    crate::upload_blink(&mut client, DEFAULT_PROGRAM_ID).unwrap();
    let run = client
        .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
        .unwrap();
    assert_eq!(run.status, RunStatus::Running);
}

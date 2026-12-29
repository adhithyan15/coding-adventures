//! `sim://` through the real client: endpoints, events and the run going on.

use super::*;
use crate::DEFAULT_HOST_NONCE;
use board_vm_client::BoardVmClient;
use board_vm_host::{write_blink_module, BlinkProgram, BLINK_MODULE_LEN};
use board_vm_protocol::{decode_frame, MessageType, RunStatus, RUN_FLAG_BACKGROUND_RUN};
use board_vm_virtual::SLICES_PER_EXCHANGE;
use std::io;

const DEFAULT_PROGRAM_ID: u16 = 1;

type Client = BoardVmClient<SimTransport<Vec<u8>>, 512, 768, 768>;

fn open(endpoint: &str) -> SimTransport<Vec<u8>> {
    SimTransport::new(SimLink::open(endpoint).unwrap(), Vec::new())
}

fn uploaded(endpoint: &str) -> Client {
    let mut client = BoardVmClient::new(open(endpoint));
    client.hello(DEFAULT_HOST_NONCE).unwrap();
    upload_blink(&mut client);
    client
}

/// The onboard LED, blinking for ever.
fn upload_blink<T: RawFrameTransport>(client: &mut BoardVmClient<T, 512, 768, 768>) {
    let mut module = [0; BLINK_MODULE_LEN];
    let len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
    client
        .upload_program(DEFAULT_PROGRAM_ID, &module[..len])
        .unwrap();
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

/// A background slice sleeps at most once (BVM22), so sleeps bound how many
/// slices a reply covers. Which pin writes fall in which slice is the
/// runtime's business and is not pinned here.
fn sleeps(text: &str) -> usize {
    text.matches("[sim] sleep").count()
}

/// What `call` printed.
fn printed<T>(client: &mut Client, call: impl FnOnce(&mut Client) -> T) -> (T, String) {
    client.transport_mut().log.clear();
    let value = call(client);
    (value, text(client).to_owned())
}

#[test]
fn a_background_run_is_answered_after_one_slice_and_goes_on_until_stopped() {
    let mut client = uploaded("sim://uno-r4-wifi");
    // A budget of one instruction: it does not end a background run.
    let (run, log) = printed(&mut client, |c| {
        c.run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 1, 0)
    });
    assert_eq!(run.unwrap().status, RunStatus::Running);
    assert_eq!(sleeps(&log), 1, "{log}");

    // Each later exchange has what passed while it crossed the link: more
    // than one slice, and no more than the named number.
    let link = 2..=SLICES_PER_EXCHANGE as usize;
    for _ in 0..3 {
        let (_, log) = printed(&mut client, |c| c.ping().unwrap());
        assert!(link.contains(&sleeps(&log)), "{log}");
    }
    let (stop, log) = printed(&mut client, Client::stop);
    assert_eq!(stop.unwrap().status, RunStatus::Stopped);
    assert!(link.contains(&sleeps(&log)), "{log}");
    assert!(log.ends_with("[sim] D13 close\n"), "{log}");

    let (_, log) = printed(&mut client, |c| c.ping().unwrap());
    assert_eq!(log, "");
}

#[test]
fn a_tick_is_one_slice_and_every_profile_has_a_loop() {
    for (name, profile) in Profile::ALL {
        assert!(profile.advances_background_runs(), "{name}");
        let mut client = uploaded(&format!("sim://{name}"));
        let (_, log) = printed(&mut client, |c| c.transport_mut().tick());
        assert_eq!(log, "", "no run yet");
        client
            .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 100, 0)
            .unwrap();
        // A tick is at most one slice: some have nothing to print.
        let mut all = 0;
        for _ in 0..8 {
            let (_, log) = printed(&mut client, |c| c.transport_mut().tick());
            assert!(sleeps(&log) <= 1, "{name}: {log}");
            all += sleeps(&log);
        }
        assert!(all >= 2, "{name}: {all}");
    }
}

#[test]
fn a_flood_of_events_is_cut_and_counted() {
    let mut client = uploaded("sim://");
    let (_, log) = printed(&mut client, |c| c.run(DEFAULT_PROGRAM_ID, 0, 1_000, 0));
    assert_eq!(log.lines().count(), MAX_LINES_PER_EXCHANGE + 1);
    assert!(log.contains("events hidden"), "{log}");
}

#[test]
fn an_unknown_name_is_told_the_profiles() {
    for wanted in ["sim://mega", "sim://./x.scenario", "sim://# only a comment"] {
        let refusal = SimLink::open(wanted).err().unwrap();
        assert_eq!(
            refusal,
            "sim:// takes a profile (uno-r4-wifi, esp32, pico, pico-w) \
             or a scenario starting `board <profile>`"
        );
    }
    // A scenario may start with comments, and its mistakes keep their line.
    let refusal = SimLink::open("sim://# mine\n\nboard mega").err().unwrap();
    assert!(refusal.contains("scenario line 3"), "{refusal}");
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
    upload_blink(&mut client);
    let run = client
        .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
        .unwrap();
    assert_eq!(run.status, RunStatus::Running);
}

/// The schedule shared with the Elixir SDK's `Transport.Fake` (#24258).
const BACKGROUND_BLINK: &str =
    include_str!("../../../../../fixtures/board-vm/sim-background-blink.txt");

#[test]
fn a_background_blink_follows_the_schedule_the_elixir_sdk_follows() {
    let mut client = uploaded("sim://");
    let mut module = [0u8; BLINK_MODULE_LEN];
    let len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
    let hex: String = module[..len].iter().map(|b| format!("{b:02x}")).collect();

    let mut seen = format!("module {hex}\n");
    for request in ["run", "ping", "ping", "ping", "stop"] {
        let (_, log) = printed(&mut client, |c| match request {
            "run" => drop(
                c.run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 1, 0)
                    .unwrap(),
            ),
            "ping" => drop(c.ping().unwrap()),
            _ => drop(c.stop().unwrap()),
        });
        seen += &format!("request {request}\n{}", log.replace("[sim] ", ""));
    }
    let wanted: String = BACKGROUND_BLINK
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(seen, wanted);
}

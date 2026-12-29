//! End to end over the simulated board.

mod common;

use board_vm_cli::{SimLink, SIM_ENDPOINT_SCHEME};
use board_vm_session::transport::{Connector, SimBoard};
use common::{converse, sim};

const BLINK: &str = "upload 1 asm push_u16:13 push_u8:1 call:gpio_open local_set:0 \
push_u16:3 local_set:1 label:top \
local_get:0 push_true call:gpio_write push_u16:250 call:time_sleep_ms \
local_get:0 push_false call:gpio_write push_u16:250 call:time_sleep_ms \
local_get:1 push_u8:1 sub_u32 local_set:1 local_get:1 nez_u32 jump_if_true:top \
local_get:0 call:gpio_close halt";

#[test]
fn a_blink_uploads_runs_and_reports_its_pins() {
    let input =
        format!("caps\n{BLINK}\nrun 1 1000 foreground\nstop\nreset\nping\nhello\nquit\nping\n");
    let (status, lines) = converse(sim(), input.as_bytes());
    assert_eq!(status, 0);
    assert_eq!(lines.len(), 9, "nothing is answered after quit: {lines:#?}");
    assert_eq!(
        lines[0],
        "ok session version=1 connection=sim%3A%2F%2F board=esp32-devkit-v1 \
         runtime=board-vm-esp32 max_frame_payload=256"
    );
    assert!(lines[1].starts_with(
        "ok caps board=esp32-devkit-v1 runtime=board-vm-esp32 max_program_bytes=8192 \
         max_stack=32 max_handles=16 store_program=false capabilities=1:1:gpio.open,"
    ));
    assert!(
        lines[2].starts_with("ok upload program_id=1 bytes="),
        "{}",
        lines[2]
    );
    let cycle = "gpio_write:13:high;sleep:250;gpio_write:13:low;sleep:250;";
    assert!(
        lines[3].starts_with("ok run program_id=1 status=halted instructions="),
        "{}",
        lines[3]
    );
    assert!(lines[3].ends_with(&format!(
        "elapsed_ms=1500 stack_depth=0 open_handles=0 returns= \
         events=gpio_open:13:output;{}gpio_close:13",
        cycle.repeat(3)
    )));
    assert!(lines[4].starts_with("ok stop program_id=1 status=stopped"));
    assert_eq!(lines[5], "ok reset");
    assert_eq!(lines[6], "ok ping");
    assert_eq!(
        lines[7],
        "ok hello board=esp32-devkit-v1 runtime=board-vm-esp32 protocol=1 \
         max_frame_payload=256"
    );
    assert_eq!(lines[8], "ok quit");
}

#[test]
fn budget_board_errors_and_reads_are_reported_and_survivable() {
    // One deeper than the board's 32 stack slots.
    let deep = "push_u8:1 ".repeat(33);
    let input = format!(
        "run 1 10\n\
        upload 1 asm push_u8:2 push_u8:0 call:gpio_open call:gpio_read drop label:l jump:l\n\
        run 1 10\nstop\nupload 2 asm call:rtc_now drop halt\n\
        upload 3 asm {deep}halt\nbogus\n\nping\n"
    );
    let (status, lines) = converse(sim(), input.as_bytes());
    assert_eq!(status, 0);
    assert_eq!(
        lines[1],
        "err run kind=board code=512 message=invalid%20program"
    );
    assert!(lines[2].starts_with("ok upload"));
    assert!(lines[3].contains(" status=running "), "{}", lines[3]);
    assert!(lines[3].ends_with("events=gpio_open:2:input;gpio_read:2"));
    assert!(lines[4].ends_with("events=gpio_close:2"), "{}", lines[4]);
    // Valid bytecode that this board cannot run: the board refuses it.
    assert!(
        lines[5].starts_with("err upload kind=board code=513 "),
        "{}",
        lines[5]
    );
    assert!(
        lines[6].starts_with("err upload kind=board code=513 "),
        "{}",
        lines[6]
    );
    assert!(lines[7].starts_with("err request kind=unknown_request "));
    assert!(lines[8].starts_with("err request kind=empty_request "));
    assert_eq!(lines[9], "ok ping");
    assert_eq!(lines.len(), 10);
}

#[test]
fn a_background_run_is_answered_running_and_its_events_follow_until_it_halts() {
    let input = format!("{BLINK}\nrun 1 1000\nping\nping\n");
    let (_, lines) = converse(sim(), input.as_bytes());
    assert!(lines[2].contains(" status=running "), "{}", lines[2]);
    assert!(lines[2].contains("gpio_write:13:high"), "{}", lines[2]);
    // The run is not over when `run` is answered: its close comes later.
    assert!(!lines[2].contains("gpio_close:13"), "{}", lines[2]);
    assert!(
        lines[3..].iter().any(|line| line.contains("gpio_close:13")),
        "{lines:#?}"
    );
}

#[test]
fn a_refused_request_still_reports_what_the_pins_did_first() {
    // Opens a pin, then writes through a number that is not a handle.
    let input = "upload 1 asm push_u8:13 push_u8:1 call:gpio_open drop \
        push_u8:9 push_true call:gpio_write halt\nrun 1 20\n";
    let (_, lines) = converse(sim(), input.as_bytes());
    assert!(
        lines[2].starts_with(
            "err run kind=board code=512 events=gpio_open:13:output;gpio_close:13 message="
        ),
        "{}",
        lines[2]
    );
}

#[test]
fn event_lists_are_bounded_and_say_what_they_left_out() {
    // An endless toggle: far more events than the HAL or a response holds.
    let input = "upload 1 asm push_u8:5 push_u8:1 call:gpio_open local_set:0 label:t \
        local_get:0 push_true call:gpio_write jump:t\nrun 1 4000 foreground\nstop\nping\n";
    let (_, lines) = converse(sim(), input.as_bytes());
    let run = &lines[2];
    let events = run.split(" events=").nth(1).unwrap();
    let (listed, dropped) = events.split_once(" events_dropped=").unwrap();
    assert_eq!(listed.split(';').count(), 64);
    // 1 open, 999 writes in 4000 instructions and the release at the end of
    // the run; 64 listed.
    assert_eq!(dropped, "937");
    // The run is over, so nothing follows.
    assert!(!lines[3].contains("events"), "{}", lines[3]);
    assert_eq!(lines[4], "ok ping");
}

#[test]
fn an_overlong_line_is_refused_once_and_the_next_line_still_works() {
    let mut input = vec![b'x'; 100_000];
    input.extend_from_slice(b"\nping\n");
    input.extend(vec![b' '; board_vm_session::MAX_LINE_BYTES - 4]);
    input.extend_from_slice(b"ping\n");
    let (_, lines) = converse(sim(), &input);
    assert_eq!(
        lines[1],
        "err request kind=line_too_long message=the%20limit%20is%208192%20bytes"
    );
    assert_eq!(lines[2..], ["ok ping", "ok ping"]);
}

#[test]
fn the_largest_module_uploads() {
    // One upload frame carries 248 module bytes of the board's 256-byte
    // payload. 30 * (push_u32, drop) = 180 code bytes; nops fill the rest.
    let mut words = "push_u32:1 drop ".repeat(30);
    let framing = 8 + 2 + 1; // header, two-byte code length, empty pool
    words.push_str(&"nop ".repeat(248 - framing - 180));
    let (_, lines) = converse(
        sim(),
        format!("upload 9 asm {words}\nrun 9 500\n").as_bytes(),
    );
    assert!(
        lines[1].starts_with("ok upload program_id=9 bytes=248 "),
        "{}",
        lines[1]
    );
    assert!(lines[2].contains(" status=halted "), "{}", lines[2]);
}

/// Four slices of the board's loop cross the link with each request
/// (`board_vm_cli::SLICES_PER_EXCHANGE`). Each lap of this program writes
/// once, so the number is what a reply shows.
#[test]
fn four_slices_pass_while_a_request_crosses_the_link() {
    let input = "upload 1 asm push_u8:13 push_u8:1 call:gpio_open local_set:0 label:t \
        local_get:0 push_true call:gpio_write jump:t\nrun 1 1\nping\nping\n";
    let (_, lines) = converse(sim(), input.as_bytes());
    let writes = |line: &str| line.matches("gpio_write:13:high").count();
    assert_eq!(writes(&lines[2]), 1, "{}", lines[2]);
    assert_eq!(writes(&lines[3]), 4, "{}", lines[3]);
    assert_eq!(writes(&lines[4]), 4, "{}", lines[4]);
}

/// A scenario's lost clock, over `sim://`: the program that sleeps across the
/// loss and the one that asks the time after it are board faults, as on the
/// Uno R4 firmware, and the session goes on.
#[test]
fn a_lost_clock_faults_sleep_and_now_ms() {
    let endpoint = "sim://board uno-r4-wifi\nfault clock lost at_ms=500 until_reset";
    let connect: Connector<SimBoard> = Box::new(move || {
        let link = SimLink::open(endpoint).expect("the scenario loads");
        Ok((SIM_ENDPOINT_SCHEME.to_owned(), SimBoard::new(link)))
    });
    let input = "upload 1 asm push_u16:200 call:time_sleep_ms call:time_now_ms return_top\n\
        run 1 100 foreground\n\
        upload 2 asm push_u16:400 call:time_sleep_ms halt\n\
        run 2 100 foreground\n\
        upload 3 asm call:time_now_ms return_top\n\
        run 3 100 foreground\n\
        upload 4 asm push_u16:0 call:time_sleep_ms halt\n\
        run 4 100 foreground\n\
        ping\n";
    let (status, lines) = converse(connect, input.as_bytes());
    assert_eq!(status, 0);

    assert!(
        lines[2].contains(" status=halted ") && lines[2].contains("returns=u32:200"),
        "before the loss both answer: {lines:#?}"
    );
    // The sleep crosses the loss, `now_ms` comes after it, and so does a
    // sleep of nothing.
    for line in [4, 6, 8] {
        assert!(
            lines[line].starts_with("err run kind=board code=1024 "),
            "{lines:#?}"
        );
    }
    assert_eq!(lines[9], "ok ping");
}

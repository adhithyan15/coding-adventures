//! The `CAPS_REPORT` bytes of the LED firmware's board, pinned.
//!
//! A board's capability set is computed from its types (BVM22a step 3.1b),
//! so a changed slot, or a changed rule in `board-vm-uno-r4`, would change
//! what the board tells a host without any line of the firmware changing.
//! This test builds the **real** board types, `UnoR4Board<Wifi,
//! UnoR4WifiLedBackend>` and the Minima's, on the host, sends each a
//! `CAPS_QUERY`, and compares the whole response frame with bytes captured
//! from the run-time implementation these types replaced (commit
//! 981b8f4641, by running this same file there).
//!
//! Building the backend touches no hardware: its registers are reached only
//! by the calls a running program makes, and `CAPS_QUERY` makes none.
//!
//! The Arduino USB link build's backend, `UnoR4WifiPwmBackend`, exists only
//! for `target_arch = "arm"` (it calls the Arduino core), so its bytes are
//! not pinned here.

extern crate std;

use std::string::String;

use board_vm_host::HostSession;
use board_vm_uno_r4::{UnoR4Backend, UnoR4Board, UnoR4Device, UnoR4Variant};

use crate::uno_r4_wifi_backend::UnoR4WifiLedBackend;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| std::format!("{byte:02x}"))
        .collect()
}

fn caps_report<V: UnoR4Variant, B: UnoR4Backend>(mut device: UnoR4Device<V, B>) -> String {
    let mut request = [0u8; 64];
    let query = HostSession::new().caps_query_frame(&mut request).unwrap();
    let (mut payload, mut response) = ([0u8; 2048], [0u8; 2048]);
    let len = device
        .handle_raw_frame(&request[..query.len], &mut payload, &mut response)
        .unwrap();
    hex(&response[..len])
}

#[test]
fn the_wifi_led_boards_caps_report_is_unchanged() {
    let board = UnoR4Board::wifi(UnoR4WifiLedBackend::new());
    assert_eq!(
        caps_report(board.into_device(0)),
        include_str!("../fixtures/caps_report_wifi_led.hex").trim_end()
    );
}

#[test]
fn the_minima_led_boards_caps_report_is_unchanged() {
    let board = UnoR4Board::minima(UnoR4WifiLedBackend::new());
    assert_eq!(
        caps_report(board.into_device(0)),
        include_str!("../fixtures/caps_report_minima_led.hex").trim_end()
    );
}

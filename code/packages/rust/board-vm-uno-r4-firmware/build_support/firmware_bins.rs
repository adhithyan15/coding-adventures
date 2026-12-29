// Which of this crate's binaries are firmware. Included by `build.rs`, which
// gives each firmware image the linker script, and by
// `tests/firmware_bins.rs`, which checks that every binary is on one of the
// two lists.
//
// A firmware binary left off `FIRMWARE_BINS` still builds: without `link.x`
// the linker finds no entry point, discards every function and writes an
// image with no code, with only a warning. So a new binary must be listed
// here, as firmware or as a host tool.

/// The images that run on the board.
pub const FIRMWARE_BINS: [&str; 7] = [
    "uno-r4-vm-blink-smoke",
    "uno-r4-wifi-ejected-blink",
    "uno-r4-wifi-raw-blink-probe",
    "uno-r4-wifi-stream-handshake-probe",
    "uno-r4-wifi-stream-session-probe",
    "uno-r4-wifi-uart-server",
    "uno-r4-wifi-serialusb-server",
];

/// The programs that run on the host, which must not get `link.x`.
pub const HOST_BINS: [&str; 1] = ["uno-r4-wifi-serialusb-artifact"];

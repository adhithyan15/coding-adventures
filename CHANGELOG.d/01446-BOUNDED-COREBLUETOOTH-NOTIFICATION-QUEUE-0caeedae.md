### Bounded CoreBluetooth notification queue

Added selected-peripheral and notify-characteristic checks to the macOS
CoreBluetooth notification callback. Rust-owned notification bytes and queue
items are bounded before copying Foundation data; a bound violation clears the
queue and remains a typed response-too-large error through read/write/open.

Added portable queue-boundary tests and a macOS no-radio registered-selector
test. The latter requires macOS CI; physical Bluetooth behavior and OS-owned
buffers are outside this change's claims.

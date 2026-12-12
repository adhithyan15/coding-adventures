# BVMS-50 — CoreBluetooth notification identity and queue bounds

## Status and scope

This is a spec-only proposal for the macOS CoreBluetooth implementation in
`board-vm-bluetooth`. It hardens the callback that receives notification values
for the selected GATT link, before those values are copied into Rust-owned
memory. It does not change the BVM01 wire format or `BleGattIo` API, and it does
not change RFCOMM or the generic BLE frame assembly algorithm.

Separate work items own BLE deadlines and callback/reentrancy lifetime review.
This slice does not claim a bound on CoreBluetooth's internal queue, ATT packet
sizes, kernel buffers, a physical radio, main-thread scheduling, or cancellation
completion. It bounds only the Rust queue after CoreBluetooth invokes the
callback.

## Existing source path

`peripheral_did_update_value` in `src/macos_core_bluetooth.rs` currently ignores
the callback's peripheral identity, reads any characteristic's `value`, obtains
`NSData.bytes` and `NSData.length`, copies the entire range into a `Vec<u8>`, and
pushes it into an unbounded `VecDeque<Vec<u8>>`. The callback is installed on the
registered CoreBluetooth delegate. `MacosCoreBluetoothBleLink::read_notification`
later removes the oldest notification. Its current empty-read result is `Ok(0)`;
the existing generic GATT frame reader turns that into `BluetoothTransportError::Link`.

The production language-core path calls
`bluetooth_transact_wire_frame_with_backend::<_, 4096>` in
`board-vm-language-core/src/lib.rs`. The generic
`BoardBleGattTransport` wire and pending buffers therefore have a 4096-byte
capacity on that path. BVM01's advertised frame-payload field is `u16`, but
this proposal does not change that protocol field or claim that all legal
wire frames fit the current concrete 4096-byte transport buffer.

## Callback admission

1. Accept a value update only when the callback's `peripheral` is the exact
   selected `state.peripheral` object and its `characteristic` is the exact
   selected `state.notify_characteristic` object. Both selected pointers must
   be non-null. Use object identity, not just UUID equality: CoreBluetooth
   subscription is attached to the selected characteristic on the selected
   peripheral.
2. Apply both identity checks before examining the callback's `error`, reading
   the characteristic value, or mutating link error state. A callback from a
   different peripheral or characteristic is ignored, including an error
   callback; it must not poison the selected link.
3. For an admitted callback with a CoreBluetooth error, preserve the existing
   callback error handling. The new queue-budget terminal state is separate
   from that existing open/IO error message path.

## Queue budget and copy ordering

The production defaults are:

| Limit | Value | Reason |
|---|---:|---|
| Maximum bytes in one notification | 4096 | Preserves one notification up to the current language-core GATT wire-buffer capacity. |
| Maximum queued notification bytes | 4096 | Caps Rust-owned notification bytes to one current production wire-buffer capacity. |
| Maximum queued notification items | 4096 | Preserves a 4096-byte wire chunk fragmented into as many as 4096 one-byte notifications, while bounding queue elements and empty notifications. |

Keep the three limits injectable through a small private, platform-neutral
queue/budget module so the same admission and accounting code can be tested on
non-macOS hosts. The CoreBluetooth callback uses that module; it must not add a
public configuration surface.

The item count bounds logical elements and their per-item Rust metadata, not
total heap allocation: `Vec` headers, deque capacity, allocator overhead, and
CoreBluetooth/Foundation buffers are outside the 4096-byte payload budget. A
4096-item cap retains the worst-case nonempty fragmentation of one 4096-byte
production wire chunk. The 4096-byte aggregate limit deliberately treats a
backlog exceeding one such chunk as overload and terminates the link; it does
not promise to buffer multiple full response chunks before the reader runs.
These are bounds on Rust-owned queued values after callback delivery, not an
ATT packet-size limit or a bound on CoreBluetooth's internal buffers.

For an admitted, successful notification callback, the order is:

1. Read the `NSData` object and its `length`; do not call `.bytes`, construct a
   Rust slice, allocate, or copy yet.
2. Check the notification length against the per-item cap; use checked addition
   for `queued_bytes + length`; and check both the aggregate-byte and item-count
   caps. Reject a would-exceed value before any byte access or copy.
3. For a nonempty value that passes all caps, read `.bytes`, verify the pointer
   is non-null, copy exactly `length` bytes once, then append that owned vector
   to the FIFO and update queued-byte accounting.
4. On a per-item, aggregate-byte, or item-count overflow, latch a typed
   `BluetoothTransportError::FrameTooLarge`, clear queued vectors and reset the
   queued-byte counter, and ignore later notifications without reading or
   copying their bytes. No partial notification is enqueued.

The `NSData.length` result is a `usize`; checked accounting must fail closed
without wrapping. For a nonempty value with a null `.bytes` pointer, preserve
the existing ignore behavior rather than constructing an invalid Rust slice.

### Empty notification policy

An admitted value with length zero is queued as an empty FIFO item without
calling `NSData.bytes`. It consumes one item slot and zero byte budget. A read
of that item returns `Ok(0)`; the existing generic GATT frame reader continues
to translate zero bytes into `BluetoothTransportError::Link`. If a valid
notification follows an empty item, it remains queued and can be consumed by a
subsequent read. A run of empty notifications is still bounded by the
4096-item limit and can trigger the same terminal overflow error.

This keeps the established empty-read error outcome while making the callback's
behavior independent of whether Foundation returns a null pointer for an empty
`NSData`.

## Terminal overflow semantics

The queue-budget error is sticky for the lifetime of the link. Once latched:

- `read_notification` returns `FrameTooLarge` before waiting for readiness or
  consuming any queued notification.
- `write_characteristic` returns `FrameTooLarge` before constructing an
  `NSData` write payload or calling CoreBluetooth's write method.
- The IO wait loop checks this typed terminal error before its ready predicate,
  so readiness or buffered data cannot hide the overflow.
- If the overflow occurs while the link is still being opened, opening fails
  through the existing `BluetoothOpenError::Backend` path. After open returns,
  read/write expose the typed transport error. Existing
  `BluetoothTransportError::as_transport_error` maps `FrameTooLarge` to
  `TransportError::ResponseTooLarge`.

Do not reset the terminal state after returning the error. The existing Drop
ordering that nulls the delegate's `_state` pointer before detaching/cancelling
CoreBluetooth objects remains unchanged.

## Required tests

### Platform-independent budget tests

Factor admission from the Objective-C byte extraction behind a small internal
copy-provider boundary. Use tiny injected limits, for example 4 bytes per
item, 6 queued bytes, and 2 items, with a provider that counts byte-copy calls.
Drive each public-to-the-queue helper path and assert:

- exact per-item, aggregate, and item-count boundaries are accepted;
- one byte over each limit returns the terminal overflow without invoking the
  copy provider;
- an invalid item after queued data clears queue and byte accounting, and the
  terminal error wins over readiness and buffered notifications;
- FIFO order is retained and popping an item releases both byte and item
  credit for later notifications;
- empty items consume item credit but zero byte credit, return zero in FIFO
  order, and leave a later valid notification available for the next read;
- a queue of empty items reaches the item cap and fails before copying.

These tests establish the Rust queue/accounting logic and the no-copy-before-
admission order. They do not stand in for the CoreBluetooth selector path.

### macOS callback integration test

Add a macOS-gated, no-radio test that creates the real registered delegate
class, installs a `CoreBluetoothState`, and invokes the registered
`peripheral:didUpdateValueForCharacteristic:error:` selector with synthetic
objects: a selected `NSObject` peripheral, a `CBMutableCharacteristic` whose
value is synthetic `NSData`, and separate wrong-peripheral/wrong-characteristic
objects. Assert that only the selected pair enqueues data, foreign callback
errors do not set the selected link's error state, and an injected tiny budget
latches overflow without queueing the oversized value. The test must not create
a `CBCentralManager`, scan, connect, or access physical hardware.

The Objective-C test should release synthetic objects and clear the delegate's
state pointer during cleanup. If the macOS runtime cannot create the synthetic
characteristic through the public Objective-C API, document that concrete test
gap rather than treating Linux `FakeBleGattIo` tests as delegate coverage.

## Evidence and limits

The Rust test seam should run on all supported build hosts for queue admission,
copy ordering, FIFO, and terminal-error precedence. The registered delegate
integration test runs only on macOS and exercises CoreBluetooth/Foundation
objects without a radio. Linux tests of `FakeBleGattIo` exercise the generic
frame transport but bypass this callback and cannot establish callback identity
or `NSData` copy ordering.

No test establishes physical BLE delivery, platform buffer limits, notification
timing, Objective-C runtime behavior on versions outside the executed macOS CI
matrix, or OS memory usage before callback delivery. No Warrant lane, fuzzing,
formal proof, or hardware assurance is introduced by this change.

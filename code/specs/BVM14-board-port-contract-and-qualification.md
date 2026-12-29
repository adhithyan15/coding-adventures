# BVM14 — Board-port contract and qualification

**Status:** cross-adapter qualification contract. ESP32 DevKit V1 is the shipping reference. Uno R4 WiFi and Raspberry Pi Pico are experimental portability backends.
**Scope:** a cross-adapter adjunct to [BVM03](BVM03-board-vm-rust-runtime.md) and [BVM06](BVM06-board-target-matrix.md). This document does not add a HAL, package API, capability, or hardware-support claim.

## Purpose and boundary

Publish a connection map with each exact board and hardware revision. The [board profile and peripheral driver contract](BVM18-board-profiles-and-peripheral-drivers.md) defines the map and the checks consumed by typed language frontends.

BVM03 defines the Rust runtime and its [HAL traits](BVM03-board-vm-rust-runtime.md#hal-traits). BVM06 defines the target matrix and [conformance requirements](BVM06-board-target-matrix.md#conformance-requirements). BVM14 narrows BVM-VER-06 into a reusable host contract-test shape and keeps software, target-build, and physical-board evidence separate. It is not a second package API specification.

The current `BoardHal` declaration in [board-vm-runtime](../packages/rust/board-vm-runtime/src/lib.rs#L109-L351) has 53 methods: seven required methods and 46 provided methods. Forty-five provided methods return `Err(HalError::UnsupportedMode)`; the remaining provided query, `supports_bootloader_reboot()`, returns `false`. The false query is not an error-valued unsupported default. These defaults are not evidence that every adapter has been exercised.

The capability bits are family-level signals. `CapabilitySet::blink_mvp()` sets `gpio_digital` and `time`; `supports()` maps GPIO IDs 0x01–0x04 to the single `gpio_digital` bit and time IDs 0x10–0x11 to `time` ([IR source](../packages/rust/board-vm-ir/src/lib.rs#L239-L245), [dispatch](../packages/rust/board-vm-ir/src/lib.rs#L342-L346)). A group bit does not prove that every pin, mode, or individual operation works on a given target. The host must also consult the selected target descriptor and its operation-specific implementation.

## Keep the ownership layers distinct

Three values describe different things and must not be conflated:

1. The runtime owns a handle-table slot and generation, and may have copied aliases of that handle on its value stack.
2. `BoardHal` methods exchange a raw `u32` adapter token. An adapter may map that token to a pin, bus, or backend-owned resource.
3. A concrete backend owns whatever hardware or SDK resource its implementation acquires.

The runtime already documents close behavior: `Ok(())` releases an owned resource; `Err(_)` leaves it owned and retryable ([GPIO close contract](../packages/rust/board-vm-runtime/src/lib.rs#L115-L120)). On a runtime close failure, the instruction has popped its active operand; tests that retry through the runtime must retain a separate live alias or use reset cleanup. On success, the runtime tombstones aliases for the exact live handle generation. It does not promise global uniqueness of raw adapter tokens. Existing state behavior is in [reset cleanup](../packages/rust/board-vm-runtime/src/lib.rs#L482-L530), [handle close](../packages/rust/board-vm-runtime/src/lib.rs#L1536-L1564), and [validation tests](../packages/rust/board-vm-runtime/tests/validation.rs#L249-L389).

A port documents whether GPIO close deconfigures the pin, releases an SDK object, or leaves an electrical state in place. A stateless adapter with a no-op close is not automatically incorrect. The test contract observes the layer that owns the resource and records the board-specific post-close policy. A host fake cannot establish voltage, pull state, or electrical safety. Host tests use an explicitly injected backend and must not acquire ambient device, serial-port, or flash authority.

## Proposed host contract

Each adapter slice binds tests to the actual public adapter and its declared descriptor. Expected event arrays and error values are literal test data authored independently of the adapter's implementation. The tests state their finite cases and do not claim full-input coverage.

### Capability and refusal mapping

- Pin the expected capability-group bits from the selected target descriptor. For each claimed GPIO/time operation, identify the actual hook or backend method that implements it.
- For a descriptor-rejected pin, expect the documented typed error (currently `InvalidPin`). For a descriptor-supported pin with an unsupported mode, expect `UnsupportedMode`. The recording backend's event list must remain empty for either refusal that should be rejected before backend dispatch.
- A valid request has an independently written expected pin, mode, operation, and event order. Backend errors are asserted as returned; the host contract does not promise rollback of partial physical effects after a backend has been called.
- Test the boundary between a raw token and its narrowed representation. If an adapter accepts a wider `u32` input than the runtime normally produces, it must reject out-of-domain tokens before they can alias a valid pin or backend resource. If the contract relies on runtime-only token preconditions, state and test that precondition at the public caller boundary.


### Literal public-adapter oracle example

For the pinned `ESP32_DEVKIT_V1` descriptor and a recording `Esp32Backend`, a future test should call the public `BoardHal` methods (not only the private normalizer) and assert these exact rows:

| Call | Expected result | Expected backend events |
|---|---|---|
| `gpio_open(6, Input)` | `Err(UnsupportedMode)` | `[]` |
| `gpio_open(34, Output)` | `Err(UnsupportedMode)` | `[]` |
| `gpio_open(99, Input)` | `Err(InvalidPin)` | `[]` |
| `gpio_open(2, Output)` | `Ok(2)` | `[Configure(2, Output)]` |
| `gpio_write(2, High)` | `Ok(())` | append `[Write(2, High)]` |

The literal pin/mode/error rows match the current descriptor helper's cases at [ESP32 adapter tests](../packages/rust/board-vm-esp32/src/lib.rs#L692-L704), while the new contract test must bind the public adapter and observe its backend. This is a proposed oracle, not an executed test. For failed-close retry, use a recording/failing Arduino backend or the public runtime's injected HAL: the ESP32, Pico, and Uno R4 GPIO close paths currently do not forward close to a backend. Do not manufacture a downstream close failure for those no-op paths.

### GPIO ownership sequence

For each tested adapter, pin the exact calls and results for `open → write/read → close`. On successful open, subsequent operations must use the returned adapter token. A failed close must return its typed error while preserving the adapter/backend ownership needed for a later retry; a successful retry releases that ownership. At the runtime layer, retain a separate handle alias for the retry and assert unrelated open handles are unchanged. On successful runtime close, assert only aliases of that exact live handle are tombstoned.

The oracle also states the expected ownership and electrical policy after success. Do not require every port to reset a pin to the same mode or level. Do not infer raw-token uniqueness from the runtime's slot/generation scheme.

A bounded Arduino family-adapter witness can use `ArduinoBoard::new(&ARDUINO_UNO_R3, recording_backend)` and output pin 13 (the generic Arduino crate has no Uno R4 descriptor), with a test backend that returns token 13: `gpio_open(13, Output) -> Ok(13)`; first `gpio_close(13) -> Err(UnsupportedMode)`; retry `gpio_close(13) -> Ok(())`. The expected backend call sequence is `[Open(13, Output), Close(13), Close(13)]`; the backend owner flag remains set after the first error and is cleared only after the successful retry. Keep the close error scripted by the test double; this demonstrates adapter forwarding and retry without claiming the physical backend can fail close.

### Time behavior

The public time hooks are `now_ms() -> u32` and `sleep_ms(u16)`. A host fake uses an explicit literal tick schedule and records each sleep request; it does not sleep or read wall time. For an elapsed-time assertion, state the actual elapsed observation interval and keep it below half the `u32` range so modular subtraction is unambiguous.

A useful independent wrap vector is start `0xffff_fff0`, sleep `0x0020`, end `0x0000_0010`, elapsed `32` milliseconds. Add zero and maximum `u16` sleep cases only where the operation contract requires them. This vector tests wrap arithmetic; it is not a claim about physical timing accuracy or a maximum runtime delay.

### Unsupported defaults

Where an adapter inherits one of `BoardHal`'s 45 error-returning defaults, it must preserve the exact `UnsupportedMode` refusal and must not manufacture a success value. `supports_bootloader_reboot()` is the separate false-valued query default, not an `UnsupportedMode` error. Bootloader reboot is advertised only when that query is true and the backend operation is implemented. Adapter-specific backend trait defaults can have different semantics and must be inventoried separately. Test advertised and implemented operation mappings separately.

### The first drive of a pin: latch before direction

Added for BVM26 ("What an actuator's state
means"), whose wording this is.

**Opening must not glitch.** `gpio.open` makes the pin an output and
`gpio.write` sets its level, as two calls. A port that drives the pin low in
between turns an active-low load on for a moment. So every port must **latch
before direction**: `gpio.open` in output mode records the claim and leaves
the pin undriven, and the first `gpio.write` sets the output latch and only
then enables the driver. This needs no new instruction. It is part of the
port contract.

The rule is about the **first drive of a pin**, whatever drives it:

| Latch before direction covers | How |
| --- | --- |
| `gpio.write` | the first write sets the output latch, then enables the driver |
| `pwm.write` | the pin is undriven until the first write; the first write loads the duty, then connects the timer to the pin. An active-low PWM LED is off at duty 65535, so a pin that started at duty 0 would flash at full brightness |
| `board-vm-eject` | native code ejected from a module makes the same calls in the same order: the generated C sets the latch or the duty before the direction ([BVM20](BVM20-interactive-to-native-benchmark.md)) |

BVM26 writes the PWM row as "`pwm.open` leaves the pin undriven". The
bytecode has no `pwm.open`: `pwm.write` takes a pin number and no handle
(BVM22, "Run-time faults and release"), so the row is stated here for the
call that exists.

What this adds to the host contract tests above:

- The expected backend events for an output open change. Today's adapters
  configure the pin at `gpio_open` (`configure_gpio(pin, mode)` in the
  ESP32, Pico and Uno R4 adapters), so the literal oracle row
  `gpio_open(2, Output)` -> `[Configure(2, Output)]` describes the ports as
  they are, not as this rule requires. A port that follows the rule records
  no driving event at the open, and at the first write records the latch
  write **before** the direction change. The oracle rows are rewritten with
  the port change, not before it.
- A read of an output pin that has been opened and not yet written returns
  the pin's undriven level; it is not an error. **This rule is this
  amendment's own**: BVM26 does not state it. It follows from "leaves the
  pin undriven", and is written down so that ports agree.
- `gpio.close` and every release still end with the pin undriven (BVM22's
  safe state), whatever was latched.
- The virtual board models the rule: the output history of an active-low
  LED shows no on level before the first commanded one (BVM26 items F1 and
  I1).

A port is **qualified for glitch-free opening** only by a physical record
(**also this amendment's own addition**: BVM26 says a port must be
qualified and not how; the evidence asked for here is what this document's
gate 3 asks of any electrical claim):
an active-low load on the pin and a logic analyser or scope trace of
open-then-write-inactive that shows no active level, for `gpio.write` and,
where the port advertises `pwm`, for `pwm.write`. A host fake cannot
establish this. Until a port has that record, BVM26 refuses `load="power"`
on it; this is a second reason besides the link-loss release
(`link_loss_release`, BVM22 bit 23). No port has the record at the time of
this amendment.

### The transport contract, both directions

Added for [BVM27](BVM27-live-control.md) 2.3. A port's transport is checked
against these rules on a host fake and then on hardware (the table below):

| | Rule |
| --- | --- |
| Read | `try_read_byte` does not wait. An error is "no byte" for this poll |
| Write | `write_all` and `flush` return within `write_deadline_ms`, written or not. Past the deadline the rest of the response is dropped, `dropped_responses` is incremented, and the loop goes on. If part of the frame was written, the endpoint writes one `0x00` delimiter before its next response, so the host discards the fragment as one malformed frame instead of joining it to the next. The deadline is at least twice the time the link needs for the largest frame |
| Disconnect | Reads and writes fail at once; runs continue |
| Flood | Bytes without end are read a bounded number per poll; runs continue; memory is fixed. On a `Drops` port a `STOP` may be lost among them |
| Unread bytes | The transport holds `rx_buffer_bytes` and then does what `rx_overflow` says |

`write_deadline_ms`, `rx_buffer_bytes` and `rx_overflow` are fields of the
port's `PORT_LIMITS` (BVM27 1.1). The Uno R4's CDC write loop spins while
the host is connected and not reading; that loop gets the deadline.

## Existing source inventory

The following inventory is a source observation at main `0fc6c89a500f3d03fb9f84c1b215cfb7b88105e9`. Counts are the number of `#[test]` declarations in the cited Rust files; they are not test-run results or coverage claims.

| Surface | Existing source tests and useful cases |
|---|---|
| Runtime | [`src/lib.rs`](../packages/rust/board-vm-runtime/src/lib.rs#L2454-L2485): 58 inline tests, including `reset_cleanup_matches_bounded_mixed_slot_oracle_and_retries_only_failures`, `reset_generation_advances_once_across_persistent_close_failures`, and `successful_close_tombstones_exact_aliases_across_generations_and_stack_masks`. |
| Runtime public validation | [`tests/validation.rs`](../packages/rust/board-vm-runtime/tests/validation.rs#L249-L389): 13 tests, including `public_run_code_revokes_stale_alias_before_hal_close_after_generation_wrap` and `public_run_code_preserves_alias_and_unrelated_handle_after_failed_hal_close`; later tests include `unsupported_default_hal_methods_map_to_runtime_refusals`. |
| Arduino family adapter | [`src/lib.rs`](../packages/rust/board-vm-arduino/src/lib.rs#L184-L210): 5 inline tests. `backend_rejects_unknown_pins_before_backend_io` and `every_arduino_target_runs_blink_through_shared_backend` exercise refusal and a fake backend. `normalize_digital_pin` validates descriptor and mode before backend dispatch; `validate_token` rejects values above `u16::MAX` before narrowing (L243–L263). `ArduinoBackend` defaults are different: its open/write/close/sleep succeed, read returns `Low`, and clock returns 0 (L127–L151); those are backend-interface defaults, not the `BoardHal` UnsupportedMode defaults. |
| ESP32 adapter | [`src/lib.rs`](../packages/rust/board-vm-esp32/src/lib.rs#L497-L529): 5 inline tests, including `rejects_flash_reserved_and_input_only_output_modes` and `blink_runs_through_abstract_esp32_backend`; the rejection test calls the private normalizer, not public `BoardHal`. Source narrows a supplied token with `as u16` for descriptor lookup and `gpio_close` returns `Ok(())` without a backend close call (L503–L520). |
| Pico adapter | [`src/lib.rs`](../packages/rust/board-vm-pico/src/lib.rs#L217-L249): 6 inline tests, including `rejects_non_pico_gpio` and `blink_runs_through_abstract_pico_backend`; the rejection test calls the private normalizer, not public `BoardHal`. Source uses the same `as u16` descriptor lookup and no-op GPIO close shape (L223–L241). |
| Uno R4 family adapter | [`board-vm-uno-r4/src/lib.rs`](../packages/rust/board-vm-uno-r4/src/lib.rs#L2318-L2347): 68 inline tests, including fake-backend Blink and rejection of pin 99. Its public BoardHal adapter narrows a `u32` token to `u16` before normalization and GPIO close is a no-op (L903–L920). |
| Uno R4 firmware/backend | [`board-vm-uno-r4-firmware/src/lib.rs`](../packages/rust/board-vm-uno-r4-firmware/src/lib.rs#L1004-L1098): 35 inline tests, including smoke Blink and reset-close retry cases. The separate [CLI integration suite](../packages/rust/board-vm-uno-r4-firmware/tests/serial_usb_artifact_cli.rs#L492-L548) has 5 declarations for owned artifact/CLI stages. The concrete [WiFi LED backend](../packages/rust/board-vm-uno-r4-firmware/src/uno_r4_wifi_backend.rs#L61-L99) configures D13 output, returns constant `Low` for D13 reads, and advances a wrapping millisecond counter after `Delay`; it does not establish sampled GPIO input or wall-clock timing.  |

These declarations are useful seeds, but the inventory does not show which tests ran on any CI lane. It does not establish target compilation, firmware upload, electrical behavior, or physical-board qualification. The `BoardHal` default refusal suite and generic Blink fakes must not be counted as real hardware operations.

Source observations such as ESP32/Pico/Uno R4 token narrowing and no-op GPIO close are characterization points for future contract tests. This document does not classify them as reachable defects: runtime-produced tokens follow adapter-specific paths, and resource/electrical policy is port-specific. A future test must establish the public input precondition and observed owner before assigning a defect.

## Three qualification gates

Keep results in three separate records:

1. **Host contract tests.** Bind the tested adapter, exact source revision, test names, independent expected literals, finite case list, and negative controls. Fake-backend or runtime tests remain host software evidence.
2. **Target firmware compile.** Following [BVM10](BVM10-board-vm-verification-profiles.md) and [VER00](VER00-verified-shipping-program.md), name the board target and variant, exact compiler, SDK, and linker identities/digests, target triple and flags, source revision plus dependency-lock/build-config hashes, command and exit result, and resulting firmware artifact hash. A host test or a successful compile does not establish physical behavior.
3. **Physical smoke.** Name the exact board model/revision and MCU, firmware artifact hash, toolchain, wiring, power, transport/upload procedure, observed operation, and measurement assumptions. Distinguish a successful upload from the observed GPIO/time behavior.

### Live-control qualification on hardware

Added for [BVM27](BVM27-live-control.md) 4.5, which holds the table and
every pass line; it is not copied here so that the two cannot drift. It is
a gate-3 record, taken on each of the ESP32 DevKit V1, the Raspberry Pi
Pico and the Arduino Uno R4 WiFi (SerialUSB and UART servers), and for the
TCP server on a host. Full runs only: 30 trials per cell, with the median,
interquartile range, minimum and maximum, and everything the board sent
kept (BVM20's rules).

The checks, by name:

| Group | Checks |
| --- | --- |
| Upload | every boundary size up to `max_program_bytes`; one byte over; replace during a background run; cable pulled mid-upload |
| Link | cable pulled during a run; host stops reading; `rx_buffer_bytes` and `rx_overflow`; board reset during a foreground run; the boot nonce over 1,000 resets |
| Stop and time | `STOP` during a pin loop, a 60 s sleep and the slowest waiting call; sleep accuracy; slice turn and clock read; the peak instruction rate and the clock against the host's; a stopped clock |
| Memory | stack high-water of every stack the VM runs on; VM stack overflow on a port with its own VM stack; static RAM and flash; the Uno R4's heap high-water |
| Run records | 64 budget-ended runs in a row; longest gap between housekeeping rounds; `STORE_PROGRAM` within its timeout |
| Speed, recorded under BVM20 | lap-time distribution of `toggle`; `toggle` and `mix` medians before and after |

A port's `stop_latency_ms`, `end_timeout_ms` and `store_timeout_ms` become
`Qualified` only from this record: the measured maxima with a stated margin,
naming the record. Until then they are `Provisional`, the port is
unqualified, and its release image does not build. A missing measurement is
not a pass.

No result at one gate is inherited by another. The 18 adoption lanes in BVM10/BVM11 are not 18 shipped SDKs; host SDK adoption and firmware backend support are separate. A new board port still needs its own concrete descriptor/backend, startup and transport integration, and the exact SDK/linker target build; the existing family adapter seam alone does not provide those. A FakeHal, generic adapter test, descriptor, capability bit, or firmware compile is not a physical-board result.

## Experimental Uno R4 WiFi physical procedure

The portability run used one RA4M1 Uno R4 WiFi on macOS 26.7.3 (25G342) arm64, Arduino CLI 1.3.1, Renesas UNO core 1.5.3, host revision `b2c49d1d4c4f26e0315c7b6c45038ed444f0a4f2` with Rust 1.100.0, and the bench firmware tree at `a0c12289d94aa40ae7d309707ff684bd91034ff0`. The witness for Blink was the small L/D13 LED (P102). The 12×8 matrix has its own capability and demo.

1. **Verify and identify.** Run `shasum -a 256 -c SHA256SUMS` from the image directory and record the image hashes, checked layout and target identity. Run `arduino-cli board list` and match `arduino:renesas_uno:unor4wifi` to the physical board. Record the actual runtime and programming ports as they appear. Resolve permission to replace the sketch before programming.
2. **Enter and verify the uploader path.** The Uno presents native RA4M1 USB `2341:006D` in SerialUSB and the ESP32-S3 bridge `2341:1002` during the recovery route. On this bench, the 1200-baud touch detached native USB without a usable programming port. The working route held RESET during reconnect, armed CMSIS-DAP reset-vector catch on the identified target, and released RESET on cue. Require a read-only Arduino SAM-BA version response before upload. The bench used `arduino-cli upload -v -p "$bootloader_port" -b arduino:renesas_uno:unor4wifi --upload-property upload.use_1200bps_touch=false -i "$image"`. Record the gate, selected image and upload exit result.
3. **Exercise interactive Blink.** After flashing SerialUSB, rediscover the native port and run `board-vm smoke --port "$runtime_port" --baud 115200 --timeout-ms 5000`. Expect protocol v1 HELLO, 22 capability descriptors for this image, a 36-byte Blink upload with CRC32 `0xBAD6949E`, `Running`, PING success, and STOP with zero open handles. The 1,000 ms setting timed out during Blink on this board. Use `blink`, `ping`, and `stop` in one serial session and observe L/D13 start and cease toggling. Keep DTR asserted through observation because this firmware pulses L/D13 on CDC disconnect. Record steady LED state separately from STOP status and the electrical level returned by any instrument.
4. **Cold-boot the ejected image.** Repeat the uploader gate with the verified ejected Blink image. Disconnect the Mac and remove all board power before applying USB wall power with no data host and RESET released. Observe recurring L/D13 Blink and record the power source and witness. The tested artifact embeds the same 36-byte module with CRC32 `0xBAD6949E`. A Mac USB inventory sample during the handoff corroborates absence from the host. Record any onset or pulse timing only if measured.
5. **Restore and retest.** Repeat the supported upload route with the verified SerialUSB image, rediscover native USB, and rerun the same smoke. Record the restored firmware identity and result. Save a separate transcript for any failure and subsequent recovery.

| Reference gate | Result and bench evidence |
| --- | --- |
| Interactive | `hardware-smoke-caps-fix-5s.log` and `uno-qualification-visual-repl.log` captured the protocol results. In `uno-qualification-interactive-witness-replay.log`, using the same client and Blink generator, the operator saw L/D13 start blinking and stop after STOP. They reported a steady light after the LOW command acknowledgment. Final pin voltage remains unmeasured. |
| Standalone | `uno-qualification-standalone-upload.log` records the 26,488-byte upload. `uno-qualification-standalone-observation.md` records the operator-observed Blink on USB wall power with the Mac disconnected. |
| Restoration | `uno-qualification-restore-upload.log` records the 103,748-byte image and native port handoff. `uno-qualification-restore-smoke.log` records HELLO, CAPS, Blink upload, PING, and STOP with zero open handles. |

### Evidence required from the next board port

- Supply the actual variant descriptor and GPIO/time capability mapping, the `BoardHal` backend, target startup and linker integration, a transport that carries the existing frames, and a documented uploader and recovery route. Use the [existing host bytecode builders](../packages/rust/board-vm-host/src/lib.rs), [client transport and uploader](../packages/rust/board-vm-client/src/lib.rs), and CLI workflows for common operations.
- Record the logical indicator pin, supported GPIO mode, adapter ownership and close policy, and the board-specific behavior after STOP or disconnect. Run the public-adapter host checks above for supported cases and typed refusals. Keep compile results, protocol reports, and physical observations individually identifiable.
- Record the exact reproducible build and verified firmware identities, HELLO/CAPS, bytecode length and CRC, RUN/PING/STOP, witnessed indicator behavior, and any timing or timeout assumptions. Record the ejected firmware, observed startup from fully removed power with no data host, and restored interactive smoke when the port supports both paths. Declare the supported scope if a path is missing. Retain earlier failure transcripts alongside any successful retry.

## Test strategy and next bounded slice

The first implementation slice under BVM-VER-06 is a host-only witness for one adapter and one operation sequence. A close-failure case belongs on an adapter that forwards close to a failing backend (such as the Arduino adapter) or on the public runtime with an injected HAL; adapters whose GPIO close is a stateless no-op must not be given an artificial downstream-close-failure oracle. It should add:

- a literal valid-call trace and a literal typed-refusal oracle;
- a descriptor-invalid pin and unsupported-mode control that proves no mutating backend call occurred;
- a failed-close then successful-retry case that checks retained ownership and an unrelated owner;
- an independent wrap tick vector for the time adapter if time is in the selected slice; and
- a negative control that makes the same public-boundary test fail when the mapping, refusal, or ownership observation is deliberately wrong.

Choose the first adapter and exact case set in a reviewed implementation plan. Keep all other adapter rows open. Fuzzing is deferred; do not replace this finite contract with an unbounded campaign.

## References

- [BVM00](BVM00-board-vm-architecture.md), [BVM03](BVM03-board-vm-rust-runtime.md), [BVM05](BVM05-board-vm-blink-mvp.md), [BVM06](BVM06-board-target-matrix.md), [BVM10](BVM10-board-vm-verification-profiles.md), [BVM11 BVM-VER-06](BVM11-board-vm-ver-adoption-roadmap.md#3-delivery-queue), and [VER00](VER00-verified-shipping-program.md).
- [Issue #21720](https://github.com/adhithyan15/coding-adventures/issues/21720); preserve the separate [#20888 analyzer source hold](https://github.com/adhithyan15/coding-adventures/issues/20888) and [#20957 provider/custody gates](https://github.com/adhithyan15/coding-adventures/issues/20957).
- [BVM07](BVM07-uno-r4-wifi-feature-inventory.md) is a feature ledger, not physical GPIO qualification. The Uno R4 concrete backend source is [`uno_r4_wifi_backend.rs`](../packages/rust/board-vm-uno-r4-firmware/src/uno_r4_wifi_backend.rs#L36-L99).

## Review record

- 2026-12-16: proposed from the pinned main source inventory above. Source inspection only; no tests, target builds, firmware upload, or hardware observation were run.
- 2026-12-27: added the Uno reference procedure from the physical USB and wall-charger tests and the successful SerialUSB restore. Scope is one board, firmware pair and host configuration.
- 2026-12-28: added latch before direction (BVM26), the two-direction transport contract and the live-control qualification record (BVM27). These are requirements; no port has been changed or measured against them by this amendment. The source inventory above is still the observation pinned at `0fc6c89a50`; BVM22 step 1 has since changed the GPIO close paths it describes as no-ops, and the inventory is not re-taken here.

## ESP32 DevKit V1 boardless dual-link qualification

Use the real ESP32 DevKit V1 board adapter and firmware stream endpoint with
an injected `Esp32Backend` for pin effects and virtual time. Test the actual
ESP32 board ID and GPIO2 mapping. The USB-to-UART bridge is represented by
a short-read/short-write byte stream under the production serial transport.
The fake BLE peer provides the production GATT characteristic interface with
bounded notifications. Each link has its own stream endpoint and both may
use one board runtime, as on the dual-link firmware.

The test oracle compares the same module's GPIO and clock effects across
the links. It also exercises an incomplete request, a lost response to an
executed RUN, and a provider reporting a notification count outside its
buffer. A fresh link must be able to recover without replaying RUN. STOP
must confirm zero open handles. Reserve electrical timing, USB enumeration,
radio behavior, and Flash/OTA evidence for separate hardware tests.

## Experimental cross-adapter portability gate

Keep the Uno R4 WiFi and the RP2040 Raspberry Pi Pico as real experimental
ports. ESP32 remains the physical shipping reference. The two experimental
ports exercise the shared contracts on different MCU families and retain
their named-board live and wall-power embedded-VM observations. They do not
expand the release support matrix. See [the shipping roadmap](https://github.com/adhithyan15/coding-adventures/issues/23931).

In the hardware-free gate, wrap the existing device from each real board
adapter with the same fake byte-stream endpoint. Use an injected GPIO and
time recorder. In one host sequence, discover the real descriptor, upload
and run the same board-independent time module, then bind and run the same
Blink builder using each profile's indicator pin. Check acknowledgment,
PING, STOP, zero open handles, and the expected effect sequence with an
independent expected pin. The suite includes the ESP32 reference with the
same harness. Evidence covers these adapter paths and operations. The
previous physical tests are separate, and a future port still supplies its
own profile, backend and qualification evidence.

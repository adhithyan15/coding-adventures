# BVM14 — Board-port contract and qualification

**Status:** proposed host-test and qualification contract; implementation and qualification remain open.
**Scope:** a cross-adapter adjunct to [BVM03](BVM03-board-vm-rust-runtime.md) and [BVM06](BVM06-board-target-matrix.md). This document does not add a HAL, package API, capability, or hardware-support claim.

## Purpose and boundary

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

No result at one gate is inherited by another. The 18 adoption lanes in BVM10/BVM11 are not 18 shipped SDKs; host SDK adoption and firmware backend support are separate. A new board port still needs its own concrete descriptor/backend, startup and transport integration, and the exact SDK/linker target build; the existing family adapter seam alone does not provide those. A FakeHal, generic adapter test, descriptor, capability bit, or firmware compile is not a physical-board result.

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

# BVMS-63a: Opt-in pre-dispatch admission for the local TCP board

**Status:** Stage 1 design proposal; implementation is held for independent design review.
**Issue:** #20933, stage 1.
**Base:** `origin/main` at `2ef9b56e107e70552039eb99b3faaebbc9765865`.

This specification defines only the reusable pre-dispatch admission seam needed by the later TCP server. It does not add a listener, event observer, new BVM message, device-wide limit, or default behavior change. Existing `BoardVmDevice::handle_raw_frame`, `DeviceStreamEndpoint::serve_one`, and `serve_available` remain the compatibility path. The opt-in method is used by the future TCP server and refuses requests before dispatch.

## Current source boundary

`board-vm-device::BoardVmDevice::handle_raw_frame` calls `board_vm_protocol::decode_frame` once, validates the request envelope, then dispatches the borrowed `Frame`. CRC/version/length failures are converted to the existing BVM `ERROR` response with request ID zero. Invalid request envelopes return `DeviceError::InvalidRequestEnvelope`. `DeviceStreamEndpoint::handle_wire_frame` first calls `decode_wire_frame` for COBS, delegates the raw frame to the device, and only after success encodes, writes, and flushes a response. COBS/wire/raw-capacity errors remain `DeviceStreamError`s.

The `RUN` dispatch path currently calls `decode_run_request` in `BoardVmDevice::handle_run`, before checking and acting on `RUN_FLAG_RESET_VM_BEFORE_RUN`. `RunRequest` is a copyable protocol value with flags and `instruction_budget`; the protocol decoder already validates allowed flags and payload length. The policy must share this decoded value with dispatch so it does not create a second parser or decode RUN twice.

The crate ownership is explicit: `Frame`, `RunRequest`, `decode_frame`, `decode_run_request`, and `RUN_FLAG_BACKGROUND_RUN` are from `board-vm-protocol`; `BoardHal` and `Runtime` are from `board-vm-runtime`; bytecode parsing and validation are from `board-vm-ir`. `board-vm-device` already has direct normal dependencies on all three crates. Stage 1 adds no Cargo dependency. Current `board-vm-tcp` is the host-side TCP transport/client package; it depends on `board-vm-client` and `board-vm-stream` and does not implement the future board-side server or a `BoardHal` wrapper. Any later server package that implements a wrapper around `FakeHal` as `BoardHal` must declare `board-vm-runtime` as its own direct dependency because `board-vm-loopback` does not publicly re-export that trait.

## Opt-in API shape

Add a small `DeviceRequestAdmission` policy interface at the device boundary. It has two ordered checks with one associated refusal type:

1. `admit_payload(frame)` runs after `decode_frame` and `is_board_request`, and before command-payload decoding. It can inspect the decoded payload length and return a typed refusal.
2. For a valid `RUN` payload, the shared request-preparation path decodes `RunRequest` exactly once, calls `admit_run(frame, run)`, then passes that same `RunRequest` into dispatch. Non-RUN messages have no RUN value and skip this check.

The opt-in `BoardVmDevice::handle_raw_frame_with_admission` returns either the usual device error or the policy's typed refusal. Its shared internal path preserves this order:

1. Decode CRC/version/length once with `decode_frame`; preserve the current request-ID-zero `ERROR` response for these decode failures.
2. Preserve the current request-envelope check and `DeviceError::InvalidRequestEnvelope` behavior.
3. Call `admit_payload` before payload-specific decoding. A refusal has no protocol response.
4. Decode a valid RUN payload once. A malformed RUN payload follows the existing request-ID-preserving BVM protocol-error response path; it is not reclassified as an admission refusal.
5. Call `admit_run` with the decoded `RunRequest`. A refusal occurs before any dispatch mutation.
6. Dispatch the frame and the optional predecoded RUN value. `handle_run` consumes that value instead of calling `decode_run_request` again.

The legacy `handle_raw_frame` uses the same frame/request preparation and dispatch path with an allow-all policy. Existing endpoint methods keep calling that legacy method. Add an opt-in `DeviceStreamEndpoint::serve_available_with_admission` path that reuses its existing COBS decoder and delegates to the device's opt-in method. It returns a distinct typed refusal result; on refusal it must not encode, write, or flush a BVM response. The TCP adapter will close that connection. The refusal type is generic at the device boundary; the future TCP package owns `ServerAdmissionRefusal` and maps it to connection close. No policy limit is silently clamped.

Astra review must confirm this is the smallest viable split before implementation. In particular, the implementation must not duplicate frame decoding, duplicate RUN decoding, move a refusal after dispatch, or change legacy endpoint/device error behavior.

## Stage 1 admission policy

The future TCP server applies these fixed limits only through the opt-in path:

- **Decoded request payload:** at most 256 bytes. `frame.payload.len() == 256` reaches normal dispatch; 257 is refused as `RequestPayloadTooLarge` before payload parsing or any state change. This uses the decoded payload length, not the COBS wire length or the endpoint's 256-byte response scratch buffer.
- **Foreground RUN instruction budget:** at most 100,000. A valid foreground `RunRequest` with budget 100,000 reaches normal dispatch; 100,001 is refused as `ForegroundFuelExceeded`. Apply this only when `RUN_FLAG_BACKGROUND_RUN` is clear. Background work keeps the device's existing per-poll budget behavior. Do not clamp the supplied budget.

The server sends no BVM response for either typed refusal; it closes the active client. This does not add, change, or reinterpret BVM01 error responses. The policy is a server resource limit, not authentication, a general capability grant, or an enforcement guarantee for arbitrary device callers.

## Required tests before Stage 1 acceptance

Tests use literal raw frames/payload bytes with independently specified expected error categories and response bytes. Do not encode expected requests with the production encoder under test.

- Through the opt-in device/endpoint path, prove a decoded payload of 256 bytes is not refused for size and is handed to ordinary dispatch; prove 257 bytes yields the typed refusal, no response bytes, and unchanged observable device state. Use a well-formed request envelope and valid CRC in both cases.
- Prove a valid foreground RUN at 100,000 is admitted and a valid foreground RUN at 100,001 is refused. The over-budget RUN carries `RUN_FLAG_RESET_VM_BEFORE_RUN`; first establish a loaded program and active background execution with observable HAL state. After refusal, assert the exact typed category, no response write/flush, the same loaded program, background still running, and an unchanged HAL event ledger. A named control that moves the check after dispatch or removes it must fail this state-preservation assertion.
- Prove the reset flag is not applied before admission: the refused request must not cancel background execution, reset the runtime, or close handles. Assert with independent public queries and an HAL attempt/event ledger, not only the returned refusal.
- Keep compatibility controls for the same opt-in method: CRC/version/length failures still yield the current request-ID-zero BVM `ERROR` response; malformed in-limit RUN payloads still yield the current request-ID-preserving protocol error; COBS/envelope failures retain their current `DeviceStreamError` / invalid-envelope behavior. No error class becomes a size/fuel refusal.
- Exercise existing `handle_raw_frame`, `serve_one`, and `serve_available` callers with their current behavior unchanged. The TCP end-to-end exchange and connection-close assertions belong to the later server stage, once the server exists.

These tests establish only the finite limits and refusal ordering above. They do not establish arbitrary protocol-trace correctness, OOM behavior, all integer/narrowing behavior, or that an analyzer target string constrains runtime authority.

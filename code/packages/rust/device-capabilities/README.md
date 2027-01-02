# device-capabilities

Typed facts about what a phone, tablet, desktop or browser can do: cameras,
USB host, Bluetooth LE, platform authenticator, form factor and network. A
host fills in the facts; code above queries them and never reaches into the
platform itself. Spec: [`PRN33`](../../../specs/PRN33-device-capabilities.md).

`no_std + alloc`, no I/O, no host API, no dependencies.

## Usage

```rust
use device_capabilities::*;

let tablet = DeviceFacts {
    cameras: Some(vec![Camera {
        facing: Facing::Rear,
        has_autofocus: Some(false),
        min_focus_diopters: Some(0.0),
        ..Camera::default()
    }]),
    usb_host: Presence::Present,
    ..DeviceFacts::default()
};
match tablet.cameras.as_deref() {
    Some(list) => assert_eq!(best_camera(list), Some((0, Grade::Fixed))),
    None => { /* could not list them: not the same as having none */ }
}
```

## Gathering device facts, per host

A fact you cannot learn is `None` or `Unknown`, never a guess. `Absent` (and an
empty camera list) is only for a definite "there is none". An error, a lockout,
a refused permission, an unrecognised status or a missing API (an insecure
context or policy-blocked `navigator.usb` included) is `Unknown` (`None` for
cameras). One failed sub-probe leaves the other facts as learned.

| Fact | Android | iOS | Browser | Desktop |
|---|---|---|---|---|
| facing | `CameraCharacteristics.LENS_FACING` | `AVCaptureDevice.position` | `getCapabilities().facingMode` | usually unknown or external |
| autofocus | `CONTROL_AF_AVAILABLE_MODES` has a mode other than `OFF` | `isFocusModeSupported(.autoFocus)` or `.continuousAutoFocus` | `MediaStreamTrack.getCapabilities().focusMode`, else `None` | as the camera API says, else `None` |
| minimum focus, diopters | `LENS_INFO_MINIMUM_FOCUS_DISTANCE` | `1000 / minimumFocusDistance` (millimetres); `-1` means `None` | `1 / focusDistance.min` (metres) where offered, else `None` | `None` |
| camera list | `Some` when `getCameraIdList` succeeds, else `None` | `Some` when discovery ran with camera access, else `None` | `Some` when `enumerateDevices()` succeeds with camera permission, else `None` | `Some` when enumeration succeeds, else `None` |
| USB host | `hasSystemFeature(FEATURE_USB_HOST)`: true `Present`, false `Absent` | `Unknown` (no API to ask) | `Present` if `navigator.usb`, else `Unknown` | `Present` if the OS lists a host controller, else `Unknown` |
| Bluetooth LE | `hasSystemFeature(FEATURE_BLUETOOTH_LE)`: true `Present`, false `Absent` | `Absent` on `CBManagerState.unsupported`; `Present` on `poweredOn` or `poweredOff`; else `Unknown` | `Present` if `navigator.bluetooth.getAvailability()` is true, else `Unknown` | as the OS says, else `Unknown` |
| platform authenticator | `canAuthenticate(...)`: `BIOMETRIC_SUCCESS` `Present`, `BIOMETRIC_ERROR_NO_HARDWARE` `Absent`, any other status `Unknown` | `Present` if `LAContext.canEvaluatePolicy` succeeds, else `Unknown` | `Present` if `isUserVerifyingPlatformAuthenticatorAvailable()` is true, else `Unknown` | the OS's check: available `Present`, no hardware `Absent`, else `Unknown` |
| network | `Present` only when the OS reports a validated connection (one it has checked reaches beyond the local link), `Absent` when it reports none, else `Unknown` | the same | `navigator.onLine`: false `Absent`, true `Unknown` (a link is up, but reachability is not known); `Present` only after a request to the app's own server succeeds | the same as Android |
| form factor | what the OS reports, else `Unknown` | the same | `Unknown` unless the browser says | the same as Android |

No host adapter is built yet.

## Limits

* A device states its own facts and can lie. This is not authorization.
* `Unknown` is not `Absent`. A caller deciding on a fact must take the
  cautious branch for `Unknown`.
* A place returned by `best_camera` belongs to the list it was asked of.
  After a camera is added or removed, ask again.
* A camera with no reported resolution ranks as having the fewest pixels.
* An Android lens with uncalibrated focus distance reports units that are only
  roughly diopters.
* The 5 diopter line was chosen for small printed codes and has not been
  measured across devices.

## Properties

| ID | Property | Mutant it rejects |
|---|---|---|
| DC-P1 | `grade` is `None` exactly for a nonsense distance or a zero size | nonsense distance read as not told |
| DC-P2 | sharp only when autofocus and a close distance were both reported | unreported autofocus assumed |
| DC-P3 | the grade follows PRN33's table, contradictions cautiously | "has autofocus" outweighs the distance |
| DC-P4 | the answer is a place in the caller's list, with that camera's grade; none only if all are nonsense | place counted after filtering |
| DC-P5 | no camera in the list beats the answer (grade, facing, pixels, torch) | facing before grade; 32-bit pixel count |
| DC-P6 | of equals, the first | the last of equals |
| DC-P7 | list order does not change what is chosen | the first usable camera |
| DC-P8 | adding a nonsense camera changes nothing | nonsense counted as a poor camera |
| DC-P9 | the default leaves every fact unknown | per field, a default that claims something, "no" included |

## Faults

The crate has no probe, port, parser or medium: a caller hands it typed
values, so probe errors and partial answers happen in the host that gathers
them. What can reach this crate:

| Fault | Handling | Test |
|---|---|---|
| nonsense or contradictory camera facts | not counted, or read cautiously | DC-P1 to P3, `tests/hostile.rs` |
| the same camera reported twice | the first is named | DC-P6 |
| a huge list | one pass, no allocation (by source) | `a_huge_camera_list_is_answered` |
| a camera disappears between queries | the next query answers for what is left | `a_camera_that_disappears_is_gone_from_the_next_answer` |
| the device lies | not detected (see Limits) | none |

## Evidence

The effect certificate labels the two entry points as having no effects. That
says nothing about the correctness of an answer, which is tested, not proved.

- DC-P1 to P9: `tests/properties.rs` (fixed seed, each with its mutant).
- `tests/hostile.rs`: every pair of boundary-value cameras against a sort.
- `tests/decisions.rs`: one example per rule.
- No fuzz target: nothing decodes bytes.

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code.
* **tested**: applies; tests and a written argument. This is **not** the
  registry's proof floor: no machine proof exists, so under VER15 section 4
  each such row is an unapproved exemption, not `discharged`.

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 416 | Use After Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 787 | Out-of-bounds Write | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 125 | Out-of-bounds Read | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 415 | Double Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 476 | NULL Pointer Dereference | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 190 | Integer Overflow to Buffer Boundary | tested | pixels widen to `u64`, so `u32 * u32` cannot wrap (DC-P5). No buffer is sized |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | one pass over a list the caller already holds (source review; 400,000 cameras answered) |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | excluded | no recursion in the crate |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | linear scan, no nesting (source review, not measured) |
| 208 | Observable Timing Discrepancy | excluded | no secret operands |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads or shared mutable state |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | tested | facts are a snapshot; a stale place is the host's to refresh (disappearing-camera test) |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | nonsense camera values are not counted (DC-P1, DC-P8). Truthfulness is not checked |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | only widening `u64::from`; NaN and infinity fail the range check (DC-P1) |

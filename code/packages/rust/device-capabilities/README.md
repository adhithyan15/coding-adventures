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
    cameras: vec![Camera {
        facing: Facing::Rear,
        has_autofocus: Some(false),
        min_focus_diopters: Some(0.0),
        ..Camera::default()
    }],
    usb_host: Presence::Present,
    ..DeviceFacts::default()
};
assert_eq!(best_camera(&tablet.cameras), Some((0, Grade::Fixed)));
```

## Gathering device facts, per host

A fact you cannot learn is `None` or `Presence::Unknown`, never a guess.

| Fact | Android | iOS | Browser | Desktop |
|---|---|---|---|---|
| facing | `CameraCharacteristics.LENS_FACING` | `AVCaptureDevice.position` | `getCapabilities().facingMode` | usually unknown or external |
| autofocus | `CONTROL_AF_AVAILABLE_MODES` has a mode other than `OFF` | `isFocusModeSupported(.autoFocus)` or `.continuousAutoFocus` | `MediaStreamTrack.getCapabilities().focusMode`, else `None` | as the camera API says, else `None` |
| minimum focus, diopters | `LENS_INFO_MINIMUM_FOCUS_DISTANCE` | `1000 / minimumFocusDistance` (millimetres); `-1` means `None` | `1 / focusDistance.min` (metres) where offered, else `None` | `None` |
| USB host | `PackageManager.FEATURE_USB_HOST` | `Absent` | `Present` if `navigator.usb`, else `Absent` | `Present` |
| Bluetooth LE | `FEATURE_BLUETOOTH_LE` | `Present` | `Present` if `navigator.bluetooth`, else `Unknown` | as the OS says, else `Unknown` |
| platform authenticator | `BiometricManager.canAuthenticate(...) == BIOMETRIC_SUCCESS` | `LAContext.canEvaluatePolicy` | `PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()` | the OS's own check |

No host adapter is built yet.

## Limits

* A device states its own facts and can lie. This is not authorization.
* An Android lens with uncalibrated focus distance reports units that are only
  roughly diopters.
* The 5 diopter line was chosen for small printed codes and has not been
  measured across devices.

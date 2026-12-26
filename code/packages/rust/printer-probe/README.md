# printer-probe

Which label printer is attached, what state it is in, and what would fix it.
Every host runs this one crate, so no host holds printer logic of its own. The
answer is typed (`Kind`, `Advice`, `Problem`); the caller owns every word a
person reads. Spec: the "Probe and guidance" section of
[`PRN12`](../../../specs/PRN12-print-discovery.md).

## Privacy

There is no serial number field. No model text from a device is in any answer
except inside the name of an unknown device, and that name has passed
`device_identity::admit_name`. It is a `BoundedText`, which `Debug` does not
print; a host that shows it calls `as_str()`. A short or word-like serial that
the device ID does not declare cannot be recognised.

## Read only

`probe` does no I/O. `probe_asking` may send one request, the 3-byte status
request (`ESC i S`), through your `StatusPort`: once, only to the one attached
printer it can drive, and only if you gave no status for it. First your port
drains what the printer already sent (bounded by `DRAIN_LIMIT`); if the input
does not go quiet, nothing is written. Only a frame of type "reply to status
request" counts. A reply left over from an earlier probe carries nothing to
tell it from a new one, so the drain is the only thing that stops it. The request is a
`StatusQuery`, which cannot be made outside the crate, so this crate cannot ask
a port to print, feed, cut or set anything. What your port writes is your code.

**Never run `probe_asking` while a print session holds the device.** A printer
holding half a raster line would take the 3-byte request as job data. The
crate cannot know who holds a device; the host must.
`testing::FakeStatusPort` is a fault-injecting port.

## When it refuses

`can_print` is false, and no dialect is named, when the maker is not ours; the
product id and the device ID name different models, or the ID names two; the device ID was cut
before it named a model, or cannot be read; a model shows both a disk and a
printer face, or no printer interface; the status reply names another model,
cannot be read, or reports a problem; the status request failed; or two
printers that could be driven are attached (`Kind::Several`; use
`probe_each` to let the person choose).

## Where it sits

Above `host-ports` (which defines `UsbFacts` and `Interface`, re-exported here,
so a port's answer goes straight into `probe`), `device-identity` (the 1284
device ID) and `brother-ql-raster` (USB ids
and the status reply). Below the hosts, which gather `UsbFacts` with whatever
USB API they have and then talk to the printer through their own byte link
(`device-link`). `no_std + alloc`, no I/O, no host API.

## What each host gathers

One `UsbFacts` per attached device. No host reads the serial number.

| Host | ids, classes, names | 1284 device ID | State |
|---|---|---|---|
| Linux | `/sys/bus/usb/devices/*` (`idVendor`, `idProduct`, `bDeviceClass`, `*/bInterfaceClass`) | usblp `LPIOC_GET_DEVICE_ID`, or sysfs `ieee1284_id` | built |
| Android | `UsbManager.deviceList`, `UsbDevice.getInterface` | control transfer `A1 00`, after permission | built |
| Browser | WebUSB `USBDevice` descriptors (only devices the person chose) | `controlTransferIn`, class, interface, request 0 | built |
| Windows | SetupAPI enumeration, WinUSB descriptors | `IOCTL_USBPRINT_GET_1284_ID` | documented only |
| macOS | IOKit `IOUSBHostDevice` registry properties | IOUSBHost control request | documented only |

A status reply is optional: a print session asks for it anyway.

The table is how each host could gather the facts; no host code is in this
repository's test of this crate.

## Usage

```rust
use printer_probe::*;

let disk = UsbFacts {
    vendor: 0x04F9,
    product: 0x209E,
    interfaces: vec![Interface { class: 8, subclass: 6, protocol: 0x50 }],
    ..UsbFacts::default()
};
let report = probe(&[disk]);
assert!(!report.can_print);
assert_eq!(report.kind.code(), "wrong_mode");
assert!(matches!(probe(&[]).kind, Kind::None));
```

## Models

| Model | Printer id | File-mode id | Seen on hardware | Can print |
|---|---|---|---|---|
| QL-800 | `04f9:209b` | `04f9:209e` | yes | yes |
| QL-810W | `04f9:209c` | unknown | **no** (uncertain) | no |
| QL-820NWB | `04f9:209d` | unknown | **no** (uncertain) | no |

Any Brother device that is a disk with no printer interface is reported as a
printer in file-transfer mode, so unknown file-mode ids still get help.

## Limits

* Nothing here has been run against hardware since these rules were written.
  The status request is sent without the flush and reset that the print
  dialect sends first.
* A device is what it claims to be. Do not authorize anything by the answer.
* The status reply is understood for Brother QL only.
* There is no serial number field, and one inside a device ID never comes out.

## Tests

`src/property_tests.rs` (PRN12 PP-P1 to PP-P15, each with a `cfg(test)` defect
that must falsify it), `tests/no_test_hooks.rs`, `tests/probe.rs`,
`tests/faults.rs`, `tests/hostile.rs`, `tests/serial.rs`,
`tests/fuzz_targets.rs`. Properties are sampled, not proved.

# printer-probe

Which label printer is attached, what state it is in, and what would fix it.
Every host runs this one crate, so no host holds printer logic of its own. The
answer is typed (`Kind`, `Advice`, `Problem`); the caller owns every word a
person reads. Spec: the "Probe and guidance" section of
[`PRN12`](../../../specs/PRN12-print-discovery.md).

## Privacy

No `Debug` output (of the report or of `UsbFacts`) contains the serial number
the device ID declares, even when the ID is malformed or NUL padded. A serial
that appears only in a product name, under no serial key, cannot be recognised.
Checked by `tests/serial.rs` (generated serials, property and fuzz).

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

* A device is what it claims to be. Do not authorize anything by the answer.
* The status reply is understood for Brother QL only.
* There is no serial number field, and one inside a device ID never comes out.

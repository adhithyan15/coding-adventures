# USB04 — USB on Windows (specified only)

Parent: [PRN00](PRN00-composable-print-stack.md). Relates to
[USB00](USB00-usb-host-core.md).

Status: **specified only** (default, pending confirmation). No crate,
build entry or test is created in this effort. This records two routes so the
traits stay portable, and what old Windows versions change (below).

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Two routes, two layers

Windows binds a printer (class 7) to its own driver, `usbprint.sys`. That
decides everything:

| | Route A: WinUSB | Route B: usbprint |
|---|---|---|
| Layer | seam A: `UsbHost`/`UsbDevice` | link level: a `ByteLink` |
| Driver rebind | **required** (system change, needs administrator) | none |
| Sees descriptors, endpoints, other interfaces | yes | no |
| OS print queue keeps working | no | yes (they contend for the device) |
| Device id | class request | driver ioctl |

Route B is the one to build first for printers: it asks nothing of the user's
system. Route A is for devices with no in-box driver, and for users who have
deliberately rebound one. The software never rebinds a driver itself.

## Route A — `usb-host-windows`

`std`, `target_os = "windows"`, WinUSB through `windows-sys` (allow-listed).
Depends on `usb-host-core`.

| USB00 | Windows |
|---|---|
| `devices` | SetupDi enumeration of the device interface class; ids from descriptors |
| `poll_event` | re-enumerate and feed `DeviceTracker` |
| `open` | `CreateFileW` (overlapped) + `WinUsb_Initialize` |
| configuration | `WinUsb_GetDescriptor` |
| control | `WinUsb_ControlTransfer` |
| bulk and interrupt | `WinUsb_ReadPipe` / `WinUsb_WritePipe` with a non-zero `PIPE_TRANSFER_TIMEOUT` |
| `clear_halt` | `WinUsb_ResetPipe` |
| errors | `GetLastError` mapped to `UsbError` |

A device still bound to another driver reports `AccessDenied` or `NotFound`.

## Route B — usbprint byte link

A link backend implementing `ByteLink` and discovery
([DIO00](DIO00-fault-plan-and-device-link.md)), for example
`device-link-usbprint`: enumerate `GUID_DEVINTERFACE_USBPRINT`, open with
`CreateFileW`, use overlapped `WriteFile`/`ReadFile` with cancellation at the
caller's `Wait`, and the `usbprint` ioctls for the 1284 device id, port status
and soft reset. `delivery = Buffered`; progress after a failed write is
`AtLeast`. Whether reads work depends on the device exposing a back channel.
The Windows spooler's raw mode is a third, spooler-owned path and is not
specified here.

## Old Windows: 7 and XP

A deployment may include Windows 7 or XP, often 32-bit. **(unverified)**
marks statements not checked against a source or a real machine; none of this
has been tried on either system.

### Printing routes per version

| | Windows XP | Windows 7 |
|---|---|---|
| `usbprint.sys` | in the box since Windows 2000 | in the box |
| WinUSB | SP2 and later only, installed by the WinUSB co-installer shipped with a driver package | in the box since Vista |
| Server 2003, Windows 2000 | no WinUSB | not applicable |

Sources: Microsoft Learn, "Microsoft USB printer driver (Usbprint.sys)",
"WinUSB (Winusb.sys) installation for developers" and "WinUSB (Winusb.sys)".

- **Route B (usbprint)** is the old-Windows route: no driver is installed or
  rebound. `IOCTL_USBPRINT_GET_1284_ID` is documented for current Windows;
  its behaviour on XP is unverified.
- **Route A (WinUSB) on XP** means shipping an INF, a catalog and the
  co-installer, and an administrator replacing the printer's driver. On 64-bit
  Windows 7 the package must be signed (unverified: which signature formats an
  unpatched system accepts). It is not recommended on either.
- Calls that appeared in Vista must not be used in a build meant for XP:
  `CancelIoEx` (use `CancelIo`, on the issuing thread, so one thread owns the
  handle) and `SetupDiGetDeviceProperty` (use
  `SetupDiGetDeviceRegistryProperty`) (unverified: take each import's minimum
  version from its documentation before building).

### What a native build of our stack would need

| Target | Rust support | Needed |
|---|---|---|
| Windows 7 | `x86_64-win7-windows-msvc` and `i686-win7-windows-msvc`: **tier 3**, `core`, `alloc`, `std` and `test`; no prebuilt artifacts, tested by the target's maintainer | a pinned nightly with `-Zbuild-std`, or a self-built toolchain; an MSVC-compatible linker and Windows SDK (cross-builds use `clang-cl`, `lld-link` and `xwin`); an SP1 test machine |
| Windows XP | **none**. XP was removed from the MSVC targets' support (accepted 2021); parts of `std`, panics included, were already broken. `no_std` code can still be compiled for XP if the linker is set up | `no_std + alloc` cores, hand-written Win32 bindings for the few calls, our own allocator, panic handler and entry point, XP-compatible linking; no `windows-sys`-based or `std` crate |

Sources: The rustc book, "*-win7-windows-msvc"; Rust Blog, "Updated baseline
standards for Windows targets"; rust-lang/compiler-team issue 378, "Drop
official support for Windows XP".

Third-party ways to get `std` on XP exist (the Rust9x toolchain fork, for one).
They are not used: an unaudited forked toolchain would sit under every verified
crate, and its own notes call XP coverage near complete rather than complete.

### Conclusion

1. **Edge box first.** Old computers reach the printer over the LAN
   (PRN15,
   [PRN24](PRN24-print-server-protocols.md)). Nothing here blocks them.
2. **Native Windows 7 build later, if wanted:** Route B through the win7
   targets. Keeping the core crates free of OS calls is all it asks of the code
   written now. The cost is a nightly, tier 3 lane that our CI does not have.
3. **No native XP print stack.** XP is out of support, its `std` target does not
   exist, and a `no_std` port would need a second platform layer (files with
   durable sync, threads, clocks, USB) that the edge box makes unnecessary.
   The only XP native code considered is the small optional HTTP client of
   PRN15. Revisit only if a deployment has an XP computer that must drive a USB
   printer and cannot have an edge box.

The cheapest answer for a printer cabled to an old computer is to move the
cable to the edge box.

## Serial numbers

The Windows device instance path usually **contains the serial number**. It must
not be logged or placed in errors or `DeviceAddress`; use the port location
information instead and keep the serial in `SerialNumber`.

## When built

The same bar as [USB02](USB02-usb-host-linux.md): a narrow injected seam below
the pointer code, Miri, `ffi call` and `unsafe_code` declarations,
error-mapping properties, fake, fuzz over returned buffers, 95% coverage above
the seam, and hardware acceptance before any support claim. API, ioctl and GUID
details above are to be checked against the Windows SDK and DDK headers then.

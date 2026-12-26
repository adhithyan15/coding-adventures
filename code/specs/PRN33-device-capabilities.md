# PRN33 — `device-capabilities`: what a client device can do

**Status:** Draft · **Series:** PRN (print stack) · **Crate:**
`code/packages/rust/device-capabilities`

## Purpose

Code that runs on phones, tablets, desktops and browsers needs to know what the
device can do without digging into the hardware or operating system itself.
Hosts gather facts through their platform APIs, this crate holds them as typed
values and answers questions about them, and the caller decides what to offer.
It is the client-side twin of `printer-probe` (PRN12, "Probe and guidance").

This crate holds no user-facing text and no application flows.

## Dependencies and capabilities

None. `no_std + alloc`, no I/O, no host API, empty capability manifest.

## Facts

* Cameras (list): facing, has autofocus (yes, no, unknown), minimum focus
  distance in diopters (0 = fixed focus; may be unknown), analysis resolution
  (may be unknown), torch.
* USB host: yes, no or unknown. Bluetooth LE: yes, no or unknown.
* Platform authenticator (biometric or passkey): present or not.
* Form factor: phone, tablet, desktop. Network: reachable or not.

A fact a host cannot learn is unknown, never a guess. The default value claims
no hardware and no network.

Gap: platform authenticator and network are two-valued and form factor has no
unknown, so the defaults (not present, not reachable, phone) cannot be told
apart from answers. A later change of shape is to close it.

## Camera grade

| Grade | When |
|---|---|
| broken | a distance that is not a number, negative, infinite or above 1000; or a zero width or height |
| fixed | no autofocus, or distance below 5 diopters (no closer than about 20 cm) |
| unknown | autofocus unknown or distance unknown (and not fixed) |
| sharp | autofocus and distance of at least 5 diopters |

Broken cameras are ignored. The best of the rest is chosen by grade, then
facing (rear, external, front, unknown), then pixel count (an unknown
resolution counts as none), then torch. Of equals, the first listed is chosen.
The answer is a place in the list asked about.

## Limits

A device states its own facts and can lie. The answer is not authorization.
The printer's state is still `printer-probe`'s answer.

## Properties

DC-P1 nonsense is never counted. DC-P2 a doubt is never sharp. DC-P3
contradictions read cautiously. DC-P4 the answer is a place in the caller's
list. DC-P5 nothing in the list beats it. DC-P6 of equals, the first. DC-P7
list order does not change the choice. DC-P8 a nonsense camera changes nothing.
DC-P9 the default claims nothing. Each has a test and a stand-in mutant in
`tests/properties.rs`.

## Not built

A query API over several device classes, platform probes behind injected
interfaces and a fake probe.

# DIO09 — Compact status: the box and its printers as bitsets

| Field | Value |
|---|---|
| Subject | a small, versioned, fixed-layout encoding of box and printer status |
| Parent | DIO08. Uses [DIO07](DIO07-edge-uplinks.md), [PRN02](PRN02-printer-model.md), [PRN04](PRN04-brother-ql-raster.md) |
| Status | Codec and printer-word derivation built in `printer_model::compact` (PRN02). No server, no heartbeat sender, no system-word derivation (its facts belong to the application, PRN02) |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Purpose

A heartbeat over a metered link and a local status poll need the same answer in
a few bytes: is the box working, and can each printer print. This spec gives one
encoding for both: a **system word**, one **printer word** per printer, and a
frame that holds them. It is a summary. The journal (DIO08) stays the record of
what happened, and dialect detail (the QL's raw 32-byte reply, `VendorStatus`)
is fetched separately, never packed into these words.

All integers are **little-endian**. Bit 0 is the least significant bit.

## Zero means "not reported"

A 0 bit never proves anything. A box that cannot check something leaves its bit
0. For this reason good conditions have **positive** bits (`HEALTHY`,
`JOURNAL_OK`, `CONNECTED`, `READY`): silence about them reads as not good.
Fault bits say "a fault is known"; their absence alone is not health.

## System word (u32)

| Bit | Name | Set when |
|---|---|---|
| 0 | `HEALTHY` | the service accepts work and its worker has made progress within its bound |
| 1 | `JOURNAL_OK` | no journal write has failed in this process |
| 2 | `DISK_OK` | free space was checked and is sufficient |
| 3 | `DISK_LOW` | free space was checked and is low |
| 4 | `CLOCK_SYNCED` | the wall clock is known to be synchronised |
| 5 | `WATCHDOG_ARMED` | a watchdog will restart the service if it hangs |
| 6..8 | `BEARER` | 3-bit number: 0 none or unknown, 1 Ethernet, 2 Wi-Fi, 3 LTE, 4 USB, 5 serial, 6 other, 7 reserved (read as unknown) |
| 9 | `METERED` | the bearer is metered; meaningless when `BEARER` is 0 |
| 10 | `BUDGET_LOW` | data budget at `Conserve` or `CriticalOnly` (DIO07) |
| 11 | `BUDGET_EXHAUSTED` | data budget `Exhausted` |
| 12 | `JOB_IN_DOUBT` | at least one job is in doubt |
| 13 | `CONFIRM_BACKLOG` | jobs awaiting confirmation exceed the configured threshold |
| 14 | `QUEUE_BACKLOG` | unfinished queued jobs exceed the configured threshold |
| 15 | `REBOOTED` | the box restarted and no acknowledgement has arrived since |
| 16 | `SYNC_BEHIND` | the journal holds records the server has not acknowledged, beyond the configured bound |
| 17 | `DEGRADED` | the box runs in a reduced mode (journal failed, worker stalled, lanes held after a crash loop) |
| 18..31 | reserved | 0 |

`DISK_OK` and `DISK_LOW` both 0 means unknown; both 1 is read as low.

## Printer word (u32)

| Bit | Name | Meaning | Kind |
|---|---|---|---|
| 0 | `CONNECTED` | the device is present | positive |
| 1 | `READY` | idle and able to take a job | positive |
| 2 | `PRINTING` | a job is at the printer, or it says it is printing | activity |
| 3 | `COVER_OPEN` | | fault |
| 4 | `NO_MEDIA` | nothing loaded | fault |
| 5 | `MEDIA_END` | the roll or stock ran out | fault |
| 6 | `MEDIA_MISMATCH` | wrong media type, width or length | fault |
| 7 | `CUTTER_JAM` | | fault |
| 8 | `OVERHEAT` | head overheated or cooling | fault |
| 9 | `FEED_ERROR` | media cannot be fed | fault |
| 10 | `TRANSMISSION_ERROR` | the printer or link reports communication trouble, or does not answer | fault |
| 11 | `POWER_OFF` | powered off or asleep, said by the printer or suspected | fault |
| 12 | `UNKNOWN_MODEL` | no supported model or dialect for this device | fault |
| 13 | `STALE` | the status is older than the staleness bound, or was never read | qualifier |
| 14 | `BUSY` | held by another user or process | fault |
| 15 | `HARDWARE_FAULT` | system, fan, supply or similar | fault |
| 16 | `BUFFER_FULL` | the printer's buffer overflowed | fault |
| 17 | `OTHER_FAULT` | any condition with no bit above | fault |
| 18 | `WRONG_MODE` | the device is in a mode that cannot print (Brother Editor Lite / storage mode) | fault |
| 19..31 | reserved | 0 |

Rules for the sender:

1. `READY` requires `CONNECTED`, and no fault, `PRINTING` or `STALE` bit.
2. A condition with no generic bit sets `OTHER_FAULT`. It is never dropped.
3. `STALE` keeps the last known fault bits and clears `READY`. A printer never
   observed is exactly `STALE` with age 255.
4. The staleness bound is DIO08's: three poll intervals. A service whose status
   call or print can block longer may configure a larger one and must document it.

The words are dialect-neutral: a dialect maps its own flags into
`PrinterStatus` reasons (PRN02), and the word is derived from those. A reason
with a bit of its own sets it at severity `Warning` or `Error`. A reason without
one (media or marker low, marker empty, paused, other) sets `OTHER_FAULT` only
at `Error`, so that a low-toner warning does not make a working printer look
broken. `Report` sets nothing. An overflowed reason list sets `OTHER_FAULT`. A
printer in state `Stopped` with no other fault bit sets `OTHER_FAULT`: it
needs a person, so it is never healthy.

### Brother QL mapping

From the reply of [PRN04](PRN04-brother-ql-raster.md): error information 1 is
offset 8, error information 2 is offset 9.

| Bit | Information 1 | Generic | Information 2 | Generic |
|---|---|---|---|---|
| 0 | no media | `NO_MEDIA` | replace media | `MEDIA_MISMATCH` |
| 1 | end of media | `MEDIA_END` | expansion buffer full | `BUFFER_FULL` |
| 2 | cutter jam | `CUTTER_JAM` | communication error | `TRANSMISSION_ERROR` |
| 3 | not used | `OTHER_FAULT` | communication buffer full | `BUFFER_FULL` |
| 4 | printer in use | `BUSY` | cover open | `COVER_OPEN` |
| 5 | printer turned off | `POWER_OFF` | cancel key | `OTHER_FAULT` |
| 6 | high-voltage adapter | `HARDWARE_FAULT` | media cannot be fed | `FEED_ERROR` |
| 7 | fan motor | `HARDWARE_FAULT` | system error | `HARDWARE_FAULT` |

Other fields: width 0 or media type `00` sets `NO_MEDIA`; media that does not
match the job sets `MEDIA_MISMATCH`; phase `01` sets `PRINTING`; status type
`02` with no error bit sets `OTHER_FAULT`; status type `04` sets `POWER_OFF`;
notification `03` sets `OVERHEAT` until `04`.

## Frame

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | format: bits 0..6 version (**1**), bit 7 delta |
| 1 | 4 | system word |
| 5 | 1 | printer count `N`, 0..=8 |
| 6 + 6i | 1 | slot id |
| 7 + 6i | 4 | printer word |
| 11 + 6i | 1 | age |

**Size = 6 + 6·N bytes**: 6 with no printer, 12 with one, 54 with the maximum of
eight. Slot ids are unique within a frame; which physical printer a slot is
travels in the sync (DIO08), not in every frame.

**Age** is whole units of 10 seconds since the status was read, rounded down.
254 means 2,540 s; **255 means 2,550 s or more, or never**.

A decoder rejects: an unknown version, `N` above 8, a length other than
`6 + 6·N`, and a repeated slot id. It reads nothing from a rejected frame.

### Delta form (send on change)

With bit 7 set, the layout is the same, and it lists only the printers whose
**word** differs from the previous frame the box sent; the system word is always
present. Entries carry current values, not XOR masks, so the changed bits are
`old XOR new`, computed by the receiver, and a lost or repeated datagram cannot
corrupt its picture. An age change alone is not a change. If nothing changed,
nothing is sent. If the set of slots changed, a full frame is sent.

A receiver applies a delta only if it is newer, by the sealed `(boot, seq)`,
than what it holds. An omitted printer is *not* refreshed. A delta from a new
boot leaves everything it omits unknown. A lost delta is repaired by the next
full frame.

## In the DIO08 heartbeat

The sealed body of a beat carries one **full** frame. It takes the place of the
`bearer`, budget level, health flags and per-printer health, reasons and contact
age of DIO08's `Beat`; boot, sequence, interval, clock, budget percentage, queue
counts, cursors and totals stay as they are. Change events carry the delta form.

The frame is the only part whose size this spec fixes. Added to DIO08's
96-byte, one-printer estimate *without* removing the fields it replaces, it
costs at most 12 bytes per beat: about 35 kB a month at the 15-minute LTE
interval, 0.52 MB at 60 s. Removing the replaced fields reduces that; the final
figure is unmeasured. Sealing, replay protection and keys are DIO08's: the frame
has none of its own and must not be trusted over an unauthenticated uplink.

The local API serves the same frame, so there is one derivation to test.

## Versions

* New meaning for a reserved bit keeps version 1. Senders set reserved bits to 0;
  receivers ignore them.
* Because an old receiver ignores a new bit, **a new fault bit must also** clear
  `READY` (printer) or set `DEGRADED` (system), which old receivers understand.
* A changed field, size or meaning of an existing bit needs a new version. A
  receiver that does not know the version treats every status as **unknown**.

## What a server may conclude

Three answers, never two: **healthy**, **faulted** and **unknown**.

* The box is healthy only if the DIO08 lease is `Healthy`, `HEALTHY`,
  `JOURNAL_OK`, `DISK_OK` and `CLOCK_SYNCED` are set, and none of `DISK_LOW`,
  `BUDGET_EXHAUSTED`, `JOB_IN_DOUBT`, `DEGRADED` is. A missing positive bit
  with no fault is **unknown**.
* A printer is healthy only if the box's lease is current, the word has
  `CONNECTED` and either `READY` or `PRINTING`, no fault bit, no `STALE`, and an
  age below 255. The server adds its own time since receipt to the age.
* A lapsed lease, an unknown version, a rejected frame or a slot missing from a
  full frame make the printer **unknown**, not offline and never healthy.

## Test requirements

* encode then decode returns the frame, for every count 0..=8 and the size
  formula holds; truncated, over-long and repeated-slot frames are rejected;
* exhaustive over small fields: every bearer value, every age, every slot id;
* reserved bits are 0 on output and ignored on input;
* version skew: an unknown version yields unknown, a version-1 frame with a
  reserved bit set decodes as without it;
* every bit of both words decodes to its name;
* every fault the fakes can inject (PRN02 `ScriptedDevice`, storage, clock) sets
  its bit, the box handles it as DIO08 says, and the bit clears on recovery;
* a status older than the bound is never `READY`;
* a delta lists exactly the printers whose word changed, and applying full plus
  deltas reproduces the sender's words.

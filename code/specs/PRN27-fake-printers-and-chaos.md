# PRN27 — Fake printers, fault injection and chaos testing

| Field | Value |
|---|---|
| Crate | `printer-fake` (proposed): behavioural models; program `print-chaos` (proposed) |
| Layer | test support beside L2 to L4, and a black-box harness around the edge service |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [DIO00](DIO00-fault-plan-and-device-link.md), [DIO01](DIO01-mono-clock.md), [PRN02](PRN02-printer-model.md) to [PRN05](PRN05-print-session.md), [DIO09](DIO09-compact-status-bitsets.md), PRN25, [PRN26](PRN26-printer-language-parsers.md) |
| Status | specify; a first black-box version exists outside this repository (`usblp` path) |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Purpose

Cheap printers misbehave. Every layer of the stack must be shown to handle that
and to recover, against a fake that behaves like the real device, not like the
code under test. A fake that returns a chosen outcome from a port
(`ScriptedDevice`, PRN02) tests the layer above the port. It does not test the
layers below, and it cannot find a driver that mis-reads what the device really
sends.

## The fake printer

A fake printer is a behavioural model **behind the same interface as the real
device**:

| Interface | Used by | Fake side |
|---|---|---|
| `ByteLink`, `Connector` (DIO00) | `print-session`, `usb-printer-class` | `FakeByteLink`, `FakeConnector` |
| `UsbHost` / `UsbDevice` (USB00) | class drivers | the simulated printer of USB03 |
| a device file (`usblp`) | the Linux edge service | a pseudo-terminal the harness owns |
| TCP 9100 | network clients and drivers | a loopback listener |
| USB gadget | a real host computer | specified only |
| reply bytes | every dialect | `encode_status` (PRN04) and the PRN26 reply types |

It has five parts, each usable alone.

1. **Parser.** It reads the real job byte stream with the strict parser of
   [PRN26](PRN26-printer-language-parsers.md) (`brother-ql-lang`), in any
   chunking. A second, independently written decoder is kept for the fixed
   golden vectors, so that a parser bug shared by sender and fake is caught.
2. **State machine** (below).
3. **Paper.** The rows it received, as a `Raster`, so that a test can compare
   what was "printed" with the intended image.
4. **Ledger.** The ground truth of physical effects. The code under test cannot
   read it.
5. **Fault plan.** A DIO00 `FaultPlan`, consulted before each received node,
   each reply and each link operation.

### States

```text
            power on (after the enumeration delay)
 PoweredOff ----------> Idle --first raster line--> Receiving --0C/1A--> Printing
     ^   ^               ^ ^                           |                    |
     |   | auto off      | +------ done, replies ------|--------------------+
     |   +-- Asleep <----+                             | error              | error
     |                   +---- condition cleared --- Error <----------------+
     |                   Cooling <---- notification 03 ---- (from Receiving or Printing;
     +---- power pulled from any state                       04 returns to where it was)
```

`Error` holds the condition bits (PRN04 `ErrorSet`). On entering it the model
sends one error status and discards the data it has, unless the
`keeps_buffer` behaviour is switched on (see the fault catalogue). Data after an
error is discarded until the next invalidate run.

### Ledger

```rust
pub struct Entry {
    pub at: Ticks,
    pub kind: Produced,      // Full | Partial { lines } | Uncut
    pub raster: Raster,      // what is on the label
    pub connection: u32,     // which link epoch carried the data
}
```

Tests assert on it: exactly one label, a partial label, nothing. The ledger also
records **violations** by the sender: a command while printing, job bytes while
a job is in doubt (the harness marks that window), a job that does not parse, a
second writer on one device. A test fails on any violation it did not script.

The model must be deterministic for a given byte sequence, chunking, clock and
fault script.

## Fault catalogue

Each fault fires from a `FaultPlan`: scripted (at command or byte index `n`, or
at the `k`-th call of an operation) or random from a seed. "Built" means the
first harness injects it.

| Id | Fault | Model behaviour | Built |
|---|---|---|---|
| F-01 | cover open, idle | status carries `cover_open` | yes |
| F-02 | cover opened mid-job (at line `n`) | partial label, error status, data discarded | yes |
| F-03 | cover closed again at any time | condition clears; optionally prints kept data (F-30) | yes |
| F-04 | no media | `no_media`, width 0 | yes |
| F-05 | media ends mid-label | partial label, `end_of_media` | yes |
| F-06 | wrong width or type, die-cut | reply shows the loaded media | yes |
| F-07 | cutter jam at the cut | the label is printed but not cut, then the error | yes |
| F-08 | head overheat, cooling pause | `05/03`, OUT refused, `05/04`; pauses shorter and longer than every client timeout | yes |
| F-09 | media cannot be fed | error bit, nothing or partial | yes |
| F-10 | auto power-off while idle | "turned off" status, then gone | yes |
| F-11 | auto power-off in a long gap between jobs | gone when the next job arrives | yes |
| F-12 | power cycle, buffer lost | partial label, device gone, returns after the enumeration delay | yes |
| F-13 | power cycle, buffered bytes printed after power-up | a late label after the job is already in doubt | yes |
| F-14 | unplug and replug at any byte index | link errors; new connection epoch | yes (sampled indexes) |
| F-15 | stall or overrun: transfers stop until cleared (USB `clearStall`; macOS `0xe00002e8` then `0xe0005000`) | stops accepting or replying | partly: a `usblp` path only shows a write that stops |
| F-16 | short or partial writes | accepts a few bytes at a time | yes |
| F-17 | write timeout | accepts nothing past byte `n` | yes |
| F-18 | read returns 0 bytes (not end of file) | normal idle behaviour | yes |
| F-19 | truncated status reply | half a frame | yes |
| F-20 | garbage between or instead of replies | junk bytes | yes |
| F-21 | headerless reply | 32 bytes not starting `80 20 42` | yes |
| F-22 | stale reply from an earlier job or connection | queued before the job | yes |
| F-23 | replies out of order | "completed" before "printing" | yes |
| F-24 | endless reply flood | never stops sending | yes |
| F-25 | very slow device | drains and replies slowly | yes |
| F-26 | stuck: answers status, never completes | label may or may not exist | yes |
| F-27 | duplicate completion | each reply twice | yes |
| F-28 | unsolicited replies when idle | | yes |
| F-29 | wrong model or device ID string | discovery must refuse it | yes |
| F-30 | keeps its buffer across cover close or replug | late label | yes |
| F-31 | a second printer with the same ID | two nodes; neither may silently take the other's job | yes (records current behaviour) |
| F-32 | storage (Editor Lite) mode | mass-storage identity, no printer node | yes |
| F-33 | device busy (claimed elsewhere), permission denied | open fails | port fake only |
| F-34 | firmware quirks (below) | per table | yes |
| F-35 | completion reported, nothing printed (lying device) | `01` with an empty ledger | yes; **no software layer can detect it**: only a scan (PRN16, DQ04) can |

For a dialect with no status channel (PRN23, write-only links) the reply rows do
not apply and F-35 is the normal case: the outcome is `Sent`, never `Printed`.

## Per-layer harness

No layer gets a free pass on what it depends on. Each is tested against the fake
of its **direct** dependency (which can fail in every way the interface allows)
**and** against the fake printer at the bottom of the real stack.

| Layer | Direct fake | Over the real stack |
|---|---|---|
| dialect (PRN03, PRN04, PRN26) | mutated replies and jobs | the model's parser accepts every encoder output |
| `print-session` (PRN05) | `MemoryLink` + `FaultPlan` | session, `usb-printer-class`, `usb-host-fake` + model |
| `print-queue` (PRN09) | `ScriptedDevice`, faulty log media | queue, session, model |
| `print-pool` (PRN11) | scripted members and health | several models |
| edge service (PRN25) | port and journal fakes | the real binary against the model (black box) |

### Seeded simulations and invariants

A simulation draws jobs, operator actions, crashes and faults from one seed,
checks the invariants after every step, then stops injecting faults and requires
recovery.

| Id | Invariant |
|---|---|
| C-1 | no acknowledged job is lost |
| C-2 | at most one complete label per job, plus one for each reprint a person chose |
| C-3 | while a job is in doubt, no job byte is sent to that device (status queries are allowed) |
| C-4 | `printed` without an operator implies the device reported completion |
| C-5 | reported status becomes correct within a bounded time of the last change |
| C-6 | once faults stop, every job ends printed, or waits for a person with a stated reason; a held job prints by itself |
| C-7 | no panic, no unbounded memory, no unbounded wait |

C-2 excludes F-13 and F-30: there the device itself prints late. The requirement
is then that the box does not send again on its own, and that the job stays in
doubt until a person has looked.

On failure the harness **shrinks** the fault script: remove faults, then jobs,
then move byte indexes toward zero, keeping only changes that still fail, until
none does (delta debugging). It reports the seed and the minimal script, which
is committed as a regression case.

Mutant check: a box that resends after a restart must fail C-2 or C-3; one that
treats a completed write as printed must fail C-4.

## Black-box chaos harness

The deployed binary, unchanged, started as a process, driven only through its
public API and event stream.

| Seam | How |
|---|---|
| printer | `--usblp-root DIR`: a directory holding the `sys` and `dev` trees the service already reads; `dev/usb/lp0` is a link to a pseudo-terminal the harness owns. Alternatively a TCP 9100 endpoint (PRN24 client side), or a USB gadget (`g_printer` or FunctionFS on a second board; specified only) |
| storage | a temporary data directory; a file size limit makes writes really fail |
| clock | the process clock is not faked today. A `--clock` control seam is specified only; until then long-timeout cases run in real time |
| process | kill and restart at a chosen byte index; the fake printer lives on |

Limits of the pseudo-terminal, which the report of a run must not hide: unplug
shows as `EIO` or end of file, not `ENODEV`; there are no USB stalls; the kernel
buffers about a kilobyte, so "bytes written" runs slightly ahead of "bytes the
printer has".

**Soak.** The same seeded rounds for hours; fixed seeds run in the normal tests,
and environment variables set the seed and the number of rounds for long runs.

## Hardware-truth loop

A fact learned from a real device goes into a quirks table that the fake must
reproduce, with a test for each row. A row cites its evidence. A behaviour with
no evidence is marked **assumed** and is a task for the next hardware session.

### QL-800 quirks

| Id | Fact | Evidence |
|---|---|---|
| Q-1 | idle status is `80 20 42 34 38 30 …`, media type `0A` (the reference says `4A`); accept both | direct probe, 2026-12-23; bytes in PRN04 |
| Q-2 | reserved bytes 14 = `15`, 25 = `01` | same |
| Q-3 | one page: `06/01` (printing) about 42 ms after the first byte, then `01` (completed) about 1.4 s later, then `06/00` (receiving) | timed probe, 2026-12-23; PRN04 |
| Q-4 | with cover open **and** no roll, the report is "cover open"; "no media" appears once the lid is closed. The raw error bytes were not captured | bench test on Linux, 2026-12-23 |
| Q-5 | after power on, the device reappears by itself about 22 s later | bench test, 2026-12-23 |
| Q-6 | pulling the cable mid-job was seen by the service within about 2 s | bench test, 2026-12-23 |
| Q-7 | a read with nothing pending returns 0 bytes at once | direct probe (macOS), PRN04 |
| Q-8 | an IN buffer under 64 bytes overruns (`0xe00002e8`), loses the reply, and the pipe stays stalled (`0xe0005000`) until cleared | direct probe (macOS) |
| Q-9 | "Editor Lite" mode is a different USB identity (`04f9:209e`, mass storage) with no printer interface | direct probe |

Q-4 to Q-6 are recorded only as session notes; a capture (PRN26) should replace
each with bytes.

### Open, only hardware can settle

The error and status types actually sent for cover open, roll end and cutter jam
mid-job; whether the printer keeps buffered data across a cover close, replug or
power cycle (F-13, F-30); what `usblp` returns on unplug and power off; whether
a partial label really comes out, and how long; whether a cooling pause can
exceed the client's timeouts; whether status requests are answered while
printing; whether "completed" can arrive for a job whose label did not come out.

## Capabilities and verification

`printer-fake` is test support: `no_std + alloc`, `"capabilities": []`, clock and
fault plan injected. `print-chaos` declares process, file, and loopback network
capabilities; the pseudo-terminal calls are a narrow host seam of the program,
not of any library. The fake itself is tested against the golden vectors and the
quirks table, so that it cannot drift toward whatever the driver happens to do.

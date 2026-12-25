# PRN24 — The edge box as a network printer

| Field | Value |
|---|---|
| Subject | raw TCP 9100, LPD and IPP/1.1 servers in front of the print queue |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), [PRN09](PRN09-print-queue.md), DQ00, IDM00, DIO00. Access rules from PRN15 |
| Status | **Specified only.** No crate, build entry or test is created in this effort. Needed only if existing software must print through a Windows printer driver |
| `no_std` | protocol and intake logic `no_std + alloc`, `#![forbid(unsafe_code)]`; listeners are injected |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Purpose

A legacy application that can print, but cannot call a web API, prints through
the ordinary Windows spooler to the edge box. No new software is installed on
the computer: a printer is added with Windows' own dialogs.

This is the server side. [DIO03](DIO03-tcp-link.md) and
[PRN22](PRN22-pwg-raster-and-ipp-driver.md) are the client side (our stack
sending to a network printer).

Statements marked **(unverified)** have not been checked against a source or a
real machine. Titles of sources are at the end.

## What old Windows offers

| Route | Windows XP | Windows 7 | Note |
|---|---|---|---|
| raw TCP 9100 | Standard TCP/IP Port, in the box | the same | simplest (S1) |
| LPD | the same port type, set to LPR | the same | accurate byte counts need the "LPR Byte Counting" option, which spools the whole job first (S1, S2). A separate "LPR Port Monitor" component also exists (unverified) |
| IPP | internet printing by `http://` URL, XP Professional SP2 (S3); other editions unverified | Internet Printing Client, on by default (S4) | port 631 or 80 |

The Standard TCP/IP Port may also ask the device for status with SNMP
(unverified). We implement no SNMP; the setup instructions turn "SNMP status"
off.

Recommended order: **raw 9100** first; LPD when the old computer needs named
queues on one port; IPP when the user wants job state in Windows.

## Virtual printers

The box publishes named virtual printers. Each is configured, never guessed:

```rust
pub struct VirtualPrinter {
    pub name: PrinterName,             // [a-z0-9-], 1..=32
    pub format: InputFormat,           // exactly one
    pub target: Target,                // PRN09: a device or a shared lane
    pub media: MediaRequest,           // PRN07
    pub duplicates: DuplicatePolicy,   // default Hold
    pub raw_port: Option<u16>,         // raw needs one port per virtual printer
    pub lpd: bool,
    pub ipp: bool,
    pub allow: AddressRanges,          // empty: every client is refused
    pub ipp_auth: Option<PrintCredential>, // IPP only; see "Print credential"
    pub allow_cleartext_basic: bool,   // default false; see "Print credential"
}
pub enum InputFormat { Text(TextLayout), QlRaster, ZplRaster }
pub enum DuplicatePolicy { Hold, Print, Drop }
```

All listeners are **off** until configured. `allow` **denies all when empty**:
there is no "any address" default. A client outside the ranges is closed before
a byte of its request is read.

## What the old computer actually sends

The bytes are produced by the printer driver chosen on the old computer, so the
format follows the driver. Content is never sniffed to pick a parser.

| `InputFormat` | Windows driver | Turned into | Confidence |
|---|---|---|---|
| `Text` | "Generic / Text Only" | text laid out with our font on the configured media; form feed (0x0C) starts a new label | driver passes text through (S5); its code page and control bytes unverified |
| `QlRaster` | the label printer maker's own Brother QL driver, pointed at the box instead of USB | raster pages, decoded with the [PRN04](PRN04-brother-ql-raster.md) decoder; the Windows application's layout is kept | **unverified**: whether that driver works over a network port without a status back-channel |
| `ZplRaster` | a ZPL label driver | raster from `^GF` graphics inside `^XA`...`^XZ`; any other drawing command is refused | **unverified**: what a given driver emits |

Rules:

- A decoder **re-encodes nothing as a pass-through**. It produces pages
  (raster or text) that go through [PRN08](PRN08-print-plan.md), so device
  commands from the network (settings, firmware, job control) never reach the
  printer.
- `Text`: the input code page is configured (default Windows-1252). A byte with
  no character, a control sequence other than CR, LF, TAB and FF, or a line that
  does not fit is an error. Nothing is silently dropped or cut.
- PostScript, PCL, PDF, EMF, XPS and PJL wrappers are refused with a named
  reason. PostScript and PCL drivers are common on old Windows, so the setup
  instructions say which driver to pick.
- A refused job appears in the API and event stream (PRN25) as `rejected`, with the reason and
  size. It is never printed as garbage.

A new queue content kind is added per format (PRN09 `Content`), holding decoded
rows or text, not the received bytes.

## Intake: from bytes to one durable job

```text
receive (bounded) -> complete? -> decode -> identity -> duplicate check
   -> intake record synced -> PrintQueue::submit -> protocol acknowledgement
```

1. **Complete.** A job is accepted only when all of it arrived.

   | Route | Complete when |
   |---|---|
   | raw 9100 | the client closed its side normally **and** the format's end is present (`QlRaster`: final print command; `ZplRaster`: `^XZ`; `Text`: the close is the only sign) |
   | LPD | the control file and every data file arrived with their declared byte counts |
   | IPP | the request body ended, by length or final chunk, and for `Create-Job` the `last-document` |

   A reset, a timeout or a short count discards the partial job and records it.
   A truncated `Text` job closed normally cannot be detected.

2. **Acknowledge after durability.** No success is sent (LPD 0 octet, IPP
   `successful-ok`, our normal TCP close) before the job is synced. On a storage
   failure: LPD non-zero octet, IPP `server-error-internal-error`, raw a TCP
   reset. Raw 9100 has no real acknowledgement (S7), so a raw client may believe
   a failed job was sent.

3. **Identity.** A queue key is at most 64 bytes, so it is a SHA-256 digest.

## Spooler retries and duplicates

**A Windows spooler may send the same job again** after an error, a restart or a
lost reply (unverified in detail; assumed). Raw 9100 carries no job identity at
all. LPD has a job number of three digits, which repeats. An IPP `request-id`
is not a job identity. So no protocol here can tell a retry from a person
printing the same label twice on purpose.

| Route | Key | Exactly safe case |
|---|---|---|
| IPP `Send-Document` | virtual printer, server-issued job id, document number | a re-sent document for a known job is a duplicate |
| IPP `Print-Job` | virtual printer, receipt sequence number | none |
| LPD | virtual printer, client address, host, control-file name, data digest | identical re-send is recognised |
| raw 9100 | virtual printer, receipt sequence number | none |

On top of the key, every route applies a **duplicate window**: a job whose
virtual printer, client address and data digest match one received in the last
120 seconds, or an LPD key already known, is a *suspected duplicate*.

| `DuplicatePolicy` | A suspected duplicate |
|---|---|
| `Hold` (default) | is stored and acknowledged but **not** submitted to the queue; the API reports "same as job N: print again, or discard". The decision is durable and applied once |
| `Print` | is submitted as a new job |
| `Drop` | is acknowledged, recorded and not printed. For applications known never to print the same thing twice |

Nothing is ever lost silently, and by default nothing is printed twice without a
person saying so. The cost: a deliberate second copy inside the window needs one
click. Copies requested in the print dialog arrive inside one job (unverified
per driver) and are unaffected.

Held duplicates live in an intake store (a `record-log` of its own), so the
queue gains no new state. The store is bounded in **entries (default 64) and
bytes (default 32 MiB)**. When either bound would be passed, a new suspected
duplicate is **refused**: not stored and not acknowledged as received (raw: TCP
reset; LPD: non-zero octet; IPP: `server-error-busy`), and the refusal is
reported as `rejected`. An older held job is never evicted to make room.
Discarded and released entries give up their bytes at once; what remains of
them follows IDM00 retention.

**The intake log after a torn or salvaged open.** A receipt or a decision is
written as two appends, the record and then a commit record, and the job is
submitted or acknowledged only after both (DQ00), so a lost last record is never
an acknowledged one. A surviving receipt without its commit is a suspected
duplicate and is held. After a **salvage** any receipt may be gone, so every
incoming job is held, whatever `DuplicatePolicy` says, and nothing held is
released automatically, until a person clears the salvage hold, recorded as the
log's first append.

After submission, everything is [PRN09](PRN09-print-queue.md): once bytes reach
the printer, ambiguity is `InDoubt` and nothing retries automatically. These
jobs use `ConfirmationPolicy::Required`; a virtual printer may opt in to
`AutoAcceptSent`.

## Raw TCP 9100

One connection is one job. A connection that sends nothing and closes is not a
job. The server never writes on the socket: there is no status. Limits (defaults):
job size 4 MiB, idle timeout 30 s, total time 10 minutes, **4 open connections
per client address and 32 per listener**. The connection limits apply to the
raw, LPD and IPP listeners alike; a connection over either limit is closed at
once.

A raw 9100 job of **any** format whose first line is an HTTP request line (an
upper-case method, a space, a target, a space, `HTTP/` and a version) is
rejected and nothing of it is printed. A web page can make a browser send such a
request to port 9100. Decoders also refuse **leading unknown bytes**: a
`ZplRaster` job may have only spaces, tabs, CR and LF before `^XA`, and a
`QlRaster` job only the commands PRN04 defines from its first byte. A decoder
never skips ahead to find a start marker.

## LPD (RFC 1179)

| Command | Server |
|---|---|
| 01 print waiting jobs | acknowledge; the queue runs anyway |
| 02 receive job (subcommands 01 abort, 02 control file, 03 data file) | as above; control and data files accepted in either order |
| 03, 04 queue state, short and long | text listing from the queue; another client's jobs show number and state only, no user, host or job name |
| 05 remove jobs | only jobs from the same address and user, only while not yet started |

The queue name selects the virtual printer. Port 515. The server does not
require the client's source port to be 721 to 731 (RFC 1179 asks it of
clients); that number proves nothing. Repeated print lines in the control file
mean copies, bounded. File names from the client are never used as paths.

## IPP/1.1 server (RFC 8010, RFC 8011)

| Item | Requirement |
|---|---|
| endpoint | `POST /printers/{name}` with `application/ipp`, port 631; optionally also 80 |
| versions | accept 1.0 and 1.1 and answer in the request's version. Old Windows clients are reported to use 1.0 (unverified) |
| HTTP | 1.0 and 1.1; `Content-Length` and, from 1.1 clients, chunked request bodies; `Expect: 100-continue` |
| operations | `Get-Printer-Attributes`, `Validate-Job`, `Print-Job`, `Create-Job`, `Send-Document`, `Get-Job-Attributes`, `Get-Jobs`, `Cancel-Job`; others answer `server-error-operation-not-supported` |
| documents | `application/octet-stream`, interpreted as the virtual printer's configured format |
| auth | optional HTTP Basic with the virtual printer's own print credential (below); never the PRN15 API token |
| TLS | required when HTTP Basic is on, unless the virtual printer names the LAN-only cleartext exception (below) |

`Cancel-Job` is accepted only from the address that submitted the job, with the
print credential too if one is configured, and only for a job **not yet
started**; otherwise `client-error-not-authorized` or
`client-error-not-possible`. `Get-Jobs` and `Get-Job-Attributes` show no other
client's user names or job titles (`job-name`, `job-originating-user-name` and
similar are omitted).

### Print credential

`PrintCredential` is a secret of its own, one per virtual printer. It can do one
thing: submit jobs to **that** virtual printer (`Validate-Job`, `Print-Job`,
`Create-Job`, `Send-Document`) and cancel its own unstarted ones (below). It
grants no API access and nothing on another virtual printer. The PRN15 API token **is never accepted by
this listener**: the listener holds no verifier for it, and configuring the API
token (or another virtual printer's credential) as a print credential is
refused at start.

HTTP Basic sends the secret in a form anyone on the path can read, so the
listener accepts it only over TLS. A client that cannot speak TLS needs the
named exception `allow_cleartext_basic = true`. **Its risk:** anyone who can
watch the LAN reads the credential and can then print on that printer from any
allowed address until the credential is changed. The exception never applies
beyond the LAN and never widens what the credential can do. Old Windows clients
use this exception or no authentication at all.

The repository's `ipp-protocol` crate frames one read-only operation today. It
needs server-side request decoding and response encoding for the list above,
with bounded attributes.

Some Windows 7 configurations are reported to prefer RPC over HTTP for internet
printers, or to fail against non-Windows IPP servers until patched
(unverified, forum reports only). This route is therefore third.

## Status back to the client

| Queue state (PRN09) | IPP `job-state` | LPD text |
|---|---|---|
| Ready, Claimed | pending (3) | `queued` |
| held duplicate, or held by the queue | pending-held (4) | `held` |
| Started, AwaitingConfirmation | processing (5) | `printing`, `awaiting confirmation` |
| InDoubt | processing-stopped (6) | `check printer` |
| Done | completed (9) | `printed` |
| Cancelled | canceled (7) | removed |
| Dead | aborted (8) | `failed` |

`completed` is reported only for `Done`. Printer state maps from
`PrinterStatus` as in PRN22, in the reverse direction.

**The Windows queue is not the truth.** With raw and LPD, and probably with
IPP, Windows drops its own copy once sent (unverified for IPP), so an empty
Windows queue means "handed over", not "printed". The box's API (PRN25), through the web app, is where
printed, held and in-doubt are seen and resolved.

## Security

Raw 9100 and LPD are unauthenticated and unencrypted; IPP is too unless the
print credential and TLS are configured. Anyone within a virtual printer's
allowed address ranges can use an unauthenticated route. Listeners are off by
default, limited to configured address ranges (an empty list denies all), bounded in size, time and count, and never exposed outside the
LAN. Host names, user names and job titles from clients are untrusted text:
bounded, escaped, and not logged by default.

## Properties, tests, fuzz

| ID | Property | Mutant it kills |
|---|---|---|
| NP-P1 | no success is sent before the job is durable | acknowledges before sync |
| NP-P2 | a partial job never reaches the queue | submits on reset |
| NP-P3 | under `Hold`, a re-send inside the window prints nothing until a person decides | keys raw jobs by sequence with no window |
| NP-P4 | a re-sent IPP `Send-Document` for a known job adds nothing | allocates a new job |
| NP-P5 | a crash at any storage call yields zero or one job for an acknowledged receipt, never two | records the digest after submit |
| NP-P6 | no received byte is forwarded to the printer as a device command | passes `QlRaster` input through |
| NP-P7 | `completed` implies `Done` | maps `AwaitingConfirmation` to completed |
| NP-P8 | the API token is refused by the IPP listener, and Basic without TLS is refused unless the exception is set | shares one verifier with the API |
| NP-P9 | an empty `allow` accepts no connection; no connection limit or held-store bound is ever passed | treats empty as any |
| NP-P10 | a raw job of any format starting with an HTTP request line or unknown bytes prints nothing | skips ahead to `^XA` |
| NP-P11 | a client cancels only its own unstarted job and sees no other client's names or titles | cancels by job id alone |
| NP-P12 | damage to the intake log's last record, or a salvage, never prints a job twice without a person | submits before the commit record |

Fakes: scripted connections that split, stall, reset and re-send; `FaultyMedium`;
`ScriptedDevice`. Fuzz (E4): LPD commands and control files, IPP requests, the
three decoders; 10,000 iterations, 64 KiB, 8 MiB heap. Hostile: huge declared
counts, decompression expansion, endless chunked bodies, queue names with path
characters. Coverage 95%.

Acceptance, before any support claim: from XP SP3 and Windows 7 virtual or real
machines, add a printer by each route, print, induce a spooler retry (restart
the spooler mid-job, drop the network), and record what was received. The
captures become test inputs. **None of this has been run.**

## Decisions

| Question | Default, pending confirmation |
|---|---|
| first route and format | raw 9100 with `Text`; `QlRaster` after its driver is tried on a real network port |
| duplicate policy and window | `Hold`, 120 s |

## Sources

| Ref | Title |
|---|---|
| S1 | Microsoft Learn, "Standard port monitor for TCP/IP" |
| S2 | Microsoft Learn, "prnport" |
| S3 | Microsoft TechNet, "Internet Printing" |
| S4 | Microsoft TechNet, "Internet Printing and Resulting Internet Communication in Windows 7 and Windows Server 2008 R2" |
| S5 | Zebra, "Print a zpl file using the Generic Text Printer" |
| S6 | RFC 1179, "Line Printer Daemon Protocol" |
| S7 | Proxy Nodes, "Port 9100 Printing: Raw TCP for POS, Explained" (a secondary source) |
| S8 | RFC 8010 and RFC 8011, "Internet Printing Protocol/1.1" |

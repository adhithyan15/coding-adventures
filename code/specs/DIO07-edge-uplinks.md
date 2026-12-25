# DIO07 — Edge uplinks: how the box talks to other computers

| Field | Value |
|---|---|
| Subject | bearers, endpoints, route choice, data budgets and computer-to-computer protocols of an edge box |
| Parent | [PRN00](PRN00-composable-print-stack.md). Builds on [DIO00](DIO00-fault-plan-and-device-link.md), [DIO01](DIO01-mono-clock.md), [EVT00](EVT00-event-hub.md), [DQ00](DQ00-record-log.md), [DQ02](DQ02-durable-queue.md), [IDM00](IDM00-idempotency-store.md) |
| Related | DIO08 (offline, heartbeats, sync), PRN15, [PRN24](PRN24-print-server-protocols.md) |
| Status | **Specification only today; no code.** See [Status and milestones](#status-and-milestones) for what is to be built |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Purpose

[DIO00](DIO00-fault-plan-and-device-link.md) is about reaching a *device*. This
specification is about reaching *other computers*: the old PC on the same desk,
clients on the local network, and a server far away. The box must be able to do
it over USB, serial, Wi-Fi, Ethernet, LTE (cellular) and whatever comes later,
and adding one of those must not change the application protocol.

Nothing here knows about printing. The print API and the printer protocols of
[PRN24](PRN24-print-server-protocols.md) are two users of these interfaces.

A statement marked **(unverified)** is background knowledge that has not been
checked against a source or real hardware.

## Four concerns, kept apart

```text
 (4) protocols   print API (HTTP) | raw 9100 / LPD / IPP | stream requests | sync
 (3) route       which traffic may use which bearer, failover, data budget
 (2) endpoints   ByteLink | PacketLink | Connector (DIO00) | Acceptor
                   plain TCP, TLS, HTTP, WebSocket wrap these
 (1) bearers     Ethernet | Wi-Fi station/AP | LTE modem | USB gadget network
                   | USB CDC-ACM / UART console | Bluetooth PAN/SPP | future
```

| Concern | Question it answers | It never |
|---|---|---|
| bearer | is this physical path up, how good, what does it cost | carries application bytes |
| endpoint | how do bytes get to one peer | chooses a path by itself, retries a write |
| route | which bearer may this traffic use now | opens a socket |
| protocol | what is asked and answered | knows which radio or cable it is on |

There are two kinds of bearer. An **IP bearer** gives an interface on which TCP
and UDP run (Ethernet, Wi-Fi, LTE data, USB network gadget, Bluetooth PAN). A
**stream bearer** gives one byte stream to one peer (CDC-ACM, UART/RS-232,
Bluetooth SPP). A modem's AT port is control for an LTE bearer, not a stream
bearer.

## Crates

| Crate | Holds | `no_std` | Status |
|---|---|---|---|
| `uplink-model` | `Bearer`, snapshots, route policy, `Acceptor`, manager state machine | `alloc` | build |
| `uplink-fake` | fakes for every interface below, driven by `fault-plan` | `alloc` | build |
| `uplink-linux` | read-only Ethernet and Wi-Fi bearers | `std` | build |
| `uplink-budget` | durable byte accounting, token bucket, degradation level | `alloc` | specify |
| `stream-request` | request/response over a byte stream | `alloc` | specify |
| `uplink-outbox` | store-and-forward over `durable-queue` | `alloc` | specify |

All are `#![forbid(unsafe_code)]`. None depends on a print, text or layout
crate.

## (1) Bearers

```rust
pub struct BearerId(/* 1..=32 bytes, from configuration */);
pub enum BearerKind { Ethernet, WifiStation, WifiAccessPoint, Cellular,
                      UsbNetwork, UsbSerial, Uart, BtPan, BtSpp, Other }
pub enum Carries { Ip, Stream }
pub enum Zone { DirectCable, LocalNetwork, Untrusted }  // configuration only
pub enum Metered { No, Yes, Unknown }                   // Unknown counts as Yes

pub enum LinkState { Absent, Down(DownReason), Connecting, Up }
pub enum DownReason {
    AdminDown, NoCarrier, NoAddress, AuthFailed, NoSignal, SimMissing,
    SimLocked, RegistrationDenied, Unplugged, ServiceUnavailable, Unknown,
}
pub struct Snapshot {
    pub state: LinkState,
    pub metered: Metered,
    pub signal_percent: Option<u8>,
    pub counters: Option<Counters>,   // rx, tx, and an epoch that changes on reset
}
pub enum Admin { Up, Down }
pub enum BearerError { Timeout, Unsupported, AccessDenied, Unavailable, Os(i64) }

pub trait Bearer {
    fn kind(&self) -> BearerKind;
    fn carries(&self) -> Carries;
    fn snapshot(&mut self) -> Result<Snapshot, BearerError>;
    /// An observe-only bearer returns Unsupported.
    fn set_admin(&mut self, desired: Admin, wait: Wait) -> Result<(), BearerError>;
}
```

A bearer is **pulled**, not called back. One manager polls all bearers, adds
what it learned from probes, compares with the last result and publishes
changes to [`event-hub`](EVT00-event-hub.md), with the whole table as retained
state:

```rust
pub enum Reach { Unknown, LocalOnly, Captive, Online }
pub enum UplinkEvent {
    State { bearer: BearerId, state: LinkState },
    Reach { bearer: BearerId, reach: Reach },
    Metered { bearer: BearerId, metered: Metered },
    Budget { bearer: BearerId, level: BudgetLevel, used: u64, cap: u64 },
    Route { class: Traffic, chosen: Option<BearerId> },
    ClockUnsynced(bool),
}
```

`Up` means the link exists. It does **not** mean a server can be reached: only
`Reach::Online`, from a probe of the real destination, means that. On a metered
bearer any successful authenticated exchange serves as the probe, and no
separate periodic probe is sent.

Signal strength is for people and logs. Route choice never depends on it.

## Data budget

A metered bearer (LTE by default) has a configured budget. The data plan is
often small, and telemetry is ephemeral: it must never crowd out jobs.

```rust
pub struct BudgetConfig {
    pub cap_bytes: u64,        // per billing period
    pub reset_day: u8,
    pub reserve_percent: u8,   // kept for critical traffic, default 10
    pub burst_bytes: u64,
}
pub enum BudgetLevel { Normal, Conserve, CriticalOnly, Exhausted }
```

**Accounting is our own.** Every send and receive is charged as payload plus an
estimate of what the operator also bills, from a configurable table. Default
estimates, not measurements: IPv4+UDP 28 bytes per datagram (IPv6: 48); 40 to 60
bytes per TCP segment plus acknowledgements; 6 KiB for a full TLS handshake
with certificates; 200 bytes for a DNS exchange; retransmissions unseen.
Interface counters, where present, are compared and the **larger** figure wins.

**Durable.** Usage is recorded in a [`record-log`](DQ00-record-log.md) as
blocks **reserved before** they are spent, so a crash or reboot over-counts and
never under-counts, without one flash write per packet. A counter epoch change
(reboot, modem re-enumeration) adds; it never subtracts. An unreadable or
unwritable log means `Exhausted`. A missing or unsynced clock never resets the
period. Changing bearers changes which budget is charged, never clears one.

**Pacing.** A token bucket, filled on monotonic time at
`remaining bytes / remaining time` and capped at `burst_bytes`, stops one bad
day from spending the month. Critical traffic may draw ahead of the bucket, not
past the cap.

**Degradation** (defaults; each threshold configurable):

| Level | When | Allowed |
|---|---|---|
| `Normal` | under 70 % used and bucket non-empty | per route policy |
| `Conserve` | 70 % used, or bucket empty | longer heartbeat interval; no routine telemetry, logs or bulk |
| `CriticalOnly` | only the reserve remains | critical events, the job traffic they need, rare heartbeats |
| `Exhausted` | cap reached | nothing on this bearer; local service continues |

Entering a level emits `UplinkEvent::Budget`, and the next heartbeat carries it
(DIO08). The operator's own meter is the
truth: ours is a brake, not an invoice, so configure a cap below the plan's.

## (2) Endpoints

Outbound uses DIO00's `Connector`, byte links and packet links. A box also has
to **accept**, which DIO00 does not cover:

```rust
pub struct Accepted<L> { pub link: L, pub bearer: BearerId, pub peer: PeerName }
pub trait Acceptor {
    type Link;
    fn accept(&mut self, wait: Wait) -> Result<Option<Accepted<Self::Link>>, AcceptError>;
    fn close(&mut self);
}
pub enum AcceptError { AddressGone, Busy, AccessDenied, Os(i64) }

pub trait BearerDialer {
    type Link: ByteLink;
    /// Connects so that traffic leaves on `bearer`, or returns Unsupported.
    fn dial(&mut self, bearer: &BearerId, to: &Destination, wait: Wait)
        -> Result<Self::Link, DialError>;
}
pub enum DialError { Resolve, Unreachable, Refused, Timeout, TlsName, TlsChain,
                     TlsTime, Unsupported, AccessDenied, Os(i64) }
```

Every listener is bound to the address or port of **one named bearer**. There is
no listen-on-everything. A stream bearer yields one accepted link per connection
epoch.

Reuse, with the gaps found by reading the crates:

| Need | Repository crate | Gap |
|---|---|---|
| TCP | `tcp-client`, `tcp-runtime`, `tcp-server` | no bind-to-bearer on outbound; `tcp-client` declares no `net` capability today |
| TLS client | `tls-platform` (`rustls`, allowlisted) | `std` only. The `tls13-*` crates are parts, not a working client |
| HTTP client | `http1-client` | HTTP/1.0, plain only; sync needs an injected HTTP exchange over TLS |
| HTTP server | `embeddable-http-server` | owns its sockets; must accept a bound address or an injected listener |
| WebSocket | `websocket-core`, `websocket-runtime` | no `wss` |
| DNS | `dns-message`, `udp-client` | no resolver crate |

## (3) Route policy

```rust
pub enum Traffic { Critical, Control, Interactive, Bulk }
pub struct RoutePolicy {
    pub preference: Vec<BearerId>,      // e.g. ethernet, wifi, lte
    pub metered_allows: MeteredRule,    // default: everything but Bulk
    pub failback_after: Duration,       // default 30 s continuously Online
    pub fail_after: u8,                 // default 3 failed probes
}
pub enum Choice { Use(BearerId), Wait(WaitReason) }
pub fn choose(class: Traffic, size: u64, table: &[BearerState],
              policy: &RoutePolicy) -> Choice;
```

`choose` is a pure function. Rules:

1. **Replies go back where the request came from.** Route policy applies only to
   connections the box itself starts.
2. **Local traffic stays local.** A listener on a local bearer never depends on
   any uplink: clients on the LAN or a cable can print while every uplink is
   down.
3. The first bearer in `preference` that is `Up`, `Online` and permitted wins:
   for example Ethernet, then Wi-Fi, then LTE.
4. **Bulk never uses a metered or unknown-metered bearer** unless configuration
   says so. The budget level narrows this further (table above). `Critical` is
   what the degradation table calls critical.
5. If the dialer cannot pin traffic to a bearer (`Unsupported`), no restriction
   is claimed: restricted traffic waits while any forbidden bearer is `Up`.
6. Failover applies to new connections. A connection is never moved; it ends and
   the protocol above decides what is safe to repeat.
7. **The box is not a router.** It does not forward, bridge or share one bearer
   with another: a PC on the USB cable or the access point gets the box, not the
   box's LTE connection.

**No keepalive tunnels on metered bearers.** The box holds no always-on
connection there: carrier NAT timeouts make one expensive (unverified figures
vary by operator). The box initiates every exchange. A server reaches the box
only through a pull the box makes, or an optional out-of-band wake (SMS,
specified only), which means "pull now", carries no command and is rate
limited.

## (4) Computer-to-computer protocols

Over an IP bearer the protocols are the ones already specified: the PRN15 HTTP
API and dashboard, and PRN24's raw 9100, LPD and IPP. They need no change to run
over Ethernet, Wi-Fi, a USB network gadget or Bluetooth PAN.

### USB: what the box must be

A PC is a USB *host*. To be reached over a USB cable the box must act as a USB
*device* (a "gadget"). Two hosts cannot be joined by a plain cable.

| Box appears as | The PC sees | Old Windows (all unverified) |
|---|---|---|
| RNDIS network adapter | a network; HTTP and PRN24 work unchanged | driver in XP and 7, may need an `.inf` |
| CDC-NCM | a network | no in-box driver on XP or 7 |
| CDC-ECM | a network | no in-box Windows driver |
| CDC-ACM | a COM port: stream bearer | needs an `.inf` for the in-box serial driver |
| printer class (future) | a USB printer | in-box; a later bearer of its own |

The box needs a port with a USB device controller. Which single-board computers
have one, and whether that port is also the power input, depends on the model
(unverified; check before buying). A box without one can still use a serial
cable.

A network gadget gets a fixed address configured on the box. It offers the PC an
address only, **no default route and no DNS server**, so plugging the cable in
never moves the PC's internet traffic.

### Stream requests: serial and CDC-ACM

For a PC that has only a serial port or a USB cable, `stream-request` carries
the **same API** as HTTP. One handler serves both:

```rust
pub struct ApiRequest  { pub method: Method, pub path: String,
    pub content_type: Option<String>, pub idempotency_key: Option<Key>,
    pub authorization: Option<Secret>, pub body: Vec<u8> }
pub struct ApiResponse { pub status: u16, pub content_type: String, pub body: Vec<u8> }
pub trait ApiHandler { fn handle(&mut self, from: &BearerId, r: ApiRequest) -> ApiResponse; }
```

So `POST /v1/jobs?format=text` means the same thing, with the same status codes
and idempotency, on a cable as on the network.

**Framing** reuses `board-vm-protocol`: `encode_stream_frame` and
`decode_stream_frame` (version, flags, message type, request id, length,
CRC-16/CCITT-FALSE, COBS, `0x00` terminator). Our message types are in its
vendor range (`0x80` up), so these are never taken for Board VM operations.

| Type | Message | Payload |
|---|---|---|
| `0x80`, `0x81` | `Hello`, `HelloAck` | version range, nonce; chosen version, session id, maximum chunk and body |
| `0x82` | `Request` | session id, method, path, headers above, body length, SHA-256 of body |
| `0x83` | `Body` | offset, bytes |
| `0x84` | `Ack` | next expected offset |
| `0x85` | `Response` | status, content type, body length, SHA-256 of body |
| `0x86` | `Error` | code |

Rules:

1. One request at a time, stop and wait. Chunk payload is at most 512 bytes; a
   body is at most 64 KiB by default.
2. A frame with a bad CRC or bad COBS is discarded and the reader resynchronises
   at the next `0x00`. A sender starts each frame with an extra `0x00` to flush
   noise. The accumulation buffer is bounded.
3. A missing `Ack` is resent after a timeout, a bounded number of times. This
   repeats a *chunk* (identified by session, request id and offset), never an
   effect: the handler runs only after the whole body matches its length and
   digest.
4. A repeated last frame after the handler ran replays the stored response.
5. After a lost session (unplug, restart, silence) a partial request is
   discarded. The client sends `Hello` again and **repeats the whole request
   with the same idempotency key**. A state-changing request without a key is
   refused.
6. CRC-16 is weak over long data; the SHA-256 over the whole body is the real
   integrity check. Neither is authentication.

**The tiny client.** On Windows 7, PowerShell 2.0 can open a COM port through
.NET (unverified). XP has no script host that does this conveniently
(unverified), so it needs the small native client of PRN15 (`ep-send`) with a
serial transport. Both are specified only.

**No software at all.** A serial bearer may instead be configured as a one-way
virtual printer: Windows adds a "Generic / Text Only" printer on the COM port,
and the box applies PRN24's intake rules (configured format, explicit
end-of-job marker, duplicate hold). There is no acknowledgement, and silence is
never taken as the end of a job. A serial line is configured as one mode or the
other, never guessed from the bytes.

## Store and forward

Uplinks are intermittent. Nothing the box must tell a server is sent straight
from the code that produced it. Job intent and effect history replicate with the
sequence numbers and cursors of DIO08. Other
one-off messages (uploads, reports) go through an outbox, as follows.
Heartbeats use neither: only the latest matters.

**Outbound.** A message is `submit`ted to a [`durable-queue`](DQ02-durable-queue.md)
outbox with an idempotency key and fingerprint fixed at creation, one lane per
destination. The worker:

1. claims only when `choose` returns `Use`, so being offline consumes no
   attempts;
2. if connecting fails, nothing was sent: `release` with hold, and `unhold`
   after a capped, jittered backoff;
3. calls `begin_effect` before the first request byte;
4. settles `Confirmed(Device)` only when the server's reply says it durably
   holds that key. A lost reply, cut connection or crash leaves `InDoubt`;
5. resolves `InDoubt` with `Retry` and the **same key**.

Step 5 is an explicit resolution by this worker and is allowed only for a
destination configured as deduplicating by key. It never applies to printer or
other device effects (PRN00's effect line is unchanged). A destination that does
not deduplicate keeps the item `InDoubt` for a person.

A receiver remembers keys for a limited time. The worker stops retrying before
that window ends (configured `max_age`, shorter than the receiver's retention);
an older item, or one whose age cannot be known, stays `InDoubt`. A message
larger than DQ02's payload limit is a reference and digest into caller-owned
storage, uploaded in resumable parts under one key.

**Inbound** requests are idempotent: each carries an id used as the key of
whatever it creates, so a redelivery is `Duplicate` and a different body under
the same id is `Conflict`.

## Security per bearer

Trust is a configured `Zone` per bearer, never inferred from a name or address.
An unconfigured bearer is `Untrusted` and has no listener.

| Zone | Typical | Listeners | Authentication | Transport |
|---|---|---|---|---|
| `DirectCable` | USB gadget, UART | allowed | LAN client credential required by default: the PC on the cable may be compromised | plain allowed |
| `LocalNetwork` | own Ethernet or Wi-Fi, own access point | allowed | LAN client credential; PRN24 routes as PRN24 says | plain HTTP allowed (the LAN exception) |
| `Untrusted` | LTE, internet, unknown or public network | **none** | box and server authenticate each other | TLS, or DIO08's encrypted datagrams; never plain |

- **The LAN client credential** is a secret of its own for the `DirectCable`
  and `LocalNetwork` paths, one per client, distinct from the PRN15 API token,
  which is never accepted over plain transport, and from every PRN24 print
  credential. It can submit jobs, read the state of its own jobs and cancel its
  own jobs that have not started. It cannot administer or configure the box,
  pair, read another client's jobs, names or content, resolve or confirm a job,
  or release a hold. Anyone who can watch the link can read it and do those
  same things until it is revoked; that is the accepted risk.
- The plain-HTTP exception exists because old clients cannot do modern TLS. It
  covers inbound connections from a `DirectCable` or `LocalNetwork` bearer and
  nothing else.
- Outbound sync uses TLS with certificate and host-name verification over
  **every** bearer, the LAN included. There is no "ignore certificate errors"
  option. The only other outbound form is the authenticated, encrypted
  heartbeat datagram of DIO08.
- Our own access point uses WPA2 or better, never an open network. Bluetooth
  requires pairing done by a person.
- Wi-Fi keys, APN passwords, SIM PINs and tokens come from an injected
  `SecretSource`; they never appear in events, logs, errors or URLs.
- Network names, peer names, modem replies and portal pages are untrusted text:
  bounded and escaped. Values written into modem commands are validated against
  a character allowlist.

## Host services, by platform

Reusable crates receive every host service as a parameter (CLAUDE.md rules 17 to
19).

| Interface | Linux | macOS | Bare metal (ESP32 class) |
|---|---|---|---|
| link state, counters | `/sys/class/net/<if>/`; later netlink or NetworkManager over D-Bus | SystemConfiguration | Wi-Fi/Ethernet events from the vendor stack or module |
| configure Wi-Fi/AP | the operating system (administrator); later NetworkManager | the operating system | AT commands over UART to a module, or the radio stack |
| LTE | ModemManager (D-Bus), or AT on a serial port; QMI/MBIM later | not planned | AT over UART or USB |
| USB gadget | configfs plus a device controller | not available | USB device stack |
| serial | a tty | a tty | UART traits (BVM14) |
| Bluetooth | BlueZ over D-Bus | CoreBluetooth; serial ports for SPP | vendor stack |
| sockets, DNS | OS sockets | OS sockets | injected TCP/IP stack |
| time and time status | clock plus "is synchronised" | the same | injected; often no clock at boot |

The first Linux bearer **observes only**: it reads status files for the
configured interfaces, and the operating system's own tools configure Ethernet
and Wi-Fi. That needs no D-Bus library, which is not on the dependency
allowlist.

Capabilities are per named resource. `uplink-model` and `uplink-fake`: `[]`.
`uplink-linux`: `fs:read` on `/sys/class/net/<configured interface>/...` only.
The application grants `net:listen` and `net:connect` per configured address and
destination. **Gap:** [Spec 13](13-capability-security.md) has no category for
serial ports, USB gadgets, Bluetooth, netlink or D-Bus peers; these need a
taxonomy extension before those backends are built, and must not be declared as
pure.

## Fakes

Every interface has a fake driven by [`fault-plan`](DIO00-fault-plan-and-device-link.md),
using `SimClock`. No test patches anything.

| Interface | Fake |
|---|---|
| `Bearer` | `FakeBearer`: scripted states, signal, metered, counters, reset |
| `Acceptor`, `BearerDialer` | in-memory network with per-bearer reachability and byte counts |
| `ByteLink`, `PacketLink`, `Connector` | DIO00 memory links, inside `NoisyLink` (flip, drop, insert, duplicate bytes) and `HalfOpenLink` |
| probe, resolver, TLS wrapper | scripted answers: redirect, wrong body, no answer, each `DialError` |
| clock and sync status | jump, skew, absent |
| modem control | scripted AT conversation with unsolicited lines and truncation |
| gadget control | bind, host attach, detach, re-enumerate |
| budget and outbox storage | `record-log`'s `FaultyMedium` |
| secrets | missing, wrong, changed |
| remote server | dedupes by key with finite retention; can apply then lose the reply |

## Fault matrix

Every row is one test with two halves: the handling while the fault lasts, and
the recovery after it clears. A row is not covered until both halves pass. Rows
belonging to a specified-only crate are due when that crate is built.

| ID | Fault | Handling | Recovery asserted |
|---|---|---|---|
| F1 | link flaps | hold-down; no event storm; no attempt consumed | stable `failback_after`, route returns once |
| F2 | DHCP fails, or address changes | `NoAddress`; listener reports `AddressGone` | address returns; listener rebinds |
| F3 | Wi-Fi wrong password | `AuthFailed`, long backoff, no tight loop | new secret connects |
| F4 | captive portal | `Captive`; no user data or token sent to it | portal cleared, probe succeeds, backlog drains |
| F5 | LTE no signal, registration denied | `Down`; other bearer or wait | signal returns, `Online` |
| F6 | SIM missing or PIN locked | reported; a wrong PIN is tried **once**, never looped | SIM or corrected PIN, then up |
| F7 | budget runs out mid-period | levels in order; a transfer stops at the cap; local service continues | backlog drains in order when allowed again |
| F8 | billing period rolls over | exactly one reset; none while the clock is unsynced | `Normal` again, deferred traffic flows |
| F9 | reboot or counter reset mid-period | usage restored from the log, never lower | pacing resumes |
| F10 | bearer switches LTE to Wi-Fi and back mid-period | each byte charged to the bearer used; no reset | LTE budget continues where it was |
| F11 | budget log corrupt or unwritable | `Exhausted` | repaired log, counting resumes |
| F12 | DNS failure | `Resolve`, backoff; no silent switch to another resolver | resolution works, send succeeds |
| F13 | partial write or cut mid-request | `InDoubt`, same key retried | server holds exactly one copy |
| F14 | reply lost after the server applied it | as F13 | retry answered as duplicate; item `Done` |
| F15 | half-open TCP | deadline closes it | new epoch, retried safely |
| F16 | clock skew or no clock at boot | `TlsTime`, `ClockUnsynced`; verification stays on | time sync, handshake succeeds |
| F17 | TLS name or chain wrong | nothing sent; reported as security fault | correct certificate, send resumes |
| F18 | serial noise, corrupt or lost frames | discard, resync, resend chunk | request completes; handler ran once |
| F19 | serial line vanishes or goes silent | partial request discarded | new `Hello`, same key, one effect |
| F20 | USB gadget unplugged | `Unplugged`; sessions end | replug, re-enumerate, listeners return |
| F21 | modem port disappears or modem hangs | `ServiceUnavailable`, bounded timeouts | port returns, reinitialised |
| F22 | power loss around any outbox storage call | DQ02 recovery | no message lost, none applied twice |
| F23 | redelivered or conflicting inbound request | `Duplicate` or `Conflict` | next request still runs |
| F24 | peer floods, or sends very slowly | size, count and time limits | other peers are served afterwards |
| F25 | every uplink down for a long time | outbox fills to its bound, then `Full` to producers; local service stays | drains after reconnect; over-age items `InDoubt` |
| F26 | dialer cannot pin a bearer | restricted traffic waits | metered bearer goes down, traffic flows |

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| UP-P1 | `choose` never returns a forbidden bearer | treats `Unknown` metered as `No` |
| UP-P2 | with a fixed table, `choose` is stable | alternates between equal bearers |
| UP-P3 | recorded usage is never below bytes sent through the accounted link, across any crash | records after sending |
| UP-P4 | an `Untrusted` bearer never has a listener | zone defaults to `LocalNetwork` |
| UP-P5 | a stream handler runs at most once per idempotency key | runs on a repeated last chunk |
| UP-P6 | for any byte stream the frame reader terminates, stays bounded and accepts the next good frame | keeps a partial buffer after an error |
| UP-P7 | each outbox message is applied by the server exactly once under any F13 to F15 schedule within `max_age` | new key on retry |
| UP-P8 | no event, log or error contains a secret | derives `Debug` on `Secret` |
| UP-P9 | accounted bytes in a period never exceed the cap through our sends | checks the cap after sending |

E3 uses generated operation sequences against a model. E4: the stream frame
reader and messages (200,000 cases), AT reply parser and status-file parsers
(100,000 each). E5: the `choose` table and the budget level function are Warrant
candidates over small bounds; the rest is `not-yet-provable` (stateful,
byte-string loops). Coverage 95%.

The fakes prove our logic, not any radio, driver or cable. Each bearer stays
**unverified** until a recorded run on real hardware.

## Status and milestones

| Item | Status | Milestone |
|---|---|---|
| `uplink-model`, `uplink-fake` | build | 5 |
| Ethernet and Wi-Fi station, OS-configured, observe-only | build | 5 |
| listeners bound per bearer, zone rules | build | 5; binding applies to the first LAN service, whenever it ships |
| route choice (pure) and its tests | build | 5 |
| outbox | specified only | 6, needs DQ02 (milestone 2) and a server |
| stream requests over UART and CDC-ACM | specified only | 6 |
| LTE with data budget | specified only | later; no LTE traffic ships without the budget |
| USB gadget, Wi-Fi access point | specified only | later |
| Bluetooth PAN/SPP, macOS and bare-metal bearers | specified only | later |

A new bearer is one `Bearer` implementation, its fake faults, its zone, and,
for a stream bearer, an `Acceptor`. No protocol changes.

## Decisions

| Question | Default, pending confirmation |
|---|---|
| may the box ever share its uplink with a PC on its cable or access point | no |
| LAN client credential on a direct cable | required |
| metered bearers carry | everything but `Bulk`, within the budget |
| LTE cap and reserve | no default cap: LTE stays unused until one is configured |
| first computer-to-computer cable to build | serial or CDC-ACM stream requests; a network gadget after the hardware is chosen |
| reaching the box from outside its local network | not offered; the box only connects outward |

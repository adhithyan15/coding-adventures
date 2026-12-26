# PRV00: device provisioning — records, key exchange, state machines, faults

| Field | Value |
|---|---|
| Subject | giving a device with no network its network credentials, safely, over serial, a Bluetooth LE bridge or a temporary access point, started from a setup code or QR |
| Issue | [#23382](https://github.com/adhithyan15/coding-adventures/issues/23382). Tracking: [#23380](https://github.com/adhithyan15/coding-adventures/issues/23380) |
| Builds on | [DIO00](DIO00-fault-plan-and-device-link.md) (`PacketLink`, `ByteLink`, `fault-plan`), [DIO01](DIO01-mono-clock.md) (clock), [RAD00](RAD00-radio-stacks.md) (ports under the transports and the network join), [RAD01](RAD01-simulated-air.md) (simulated air), [VER00](VER00-verified-shipping-program.md) |
| External | [RFC 9383](https://www.rfc-editor.org/rfc/rfc9383) (SPAKE2+), [RFC 5869](https://www.rfc-editor.org/rfc/rfc5869) (HKDF), [RFC 8018](https://www.rfc-editor.org/rfc/rfc8018) (PBKDF2), [RFC 8439](https://www.rfc-editor.org/rfc/rfc8439) (ChaCha20-Poly1305) |
| Status | **Specification only.** No crate named here exists. Nothing has been run on hardware |

Some documents under "Builds on" may merge after this one; until then those
links do not resolve.

## 1. What and why

A device fresh out of the box has no network and often no screen or keyboard.
Someone standing near it must hand it a network name and passphrase without
anyone else reading them, changing them or taking the device over, and the
device must end up either working or exactly as it was.

This spec defines **one record protocol** for that, independent of how the bytes
travel, so that every device gets the same security and the same fault tests.

| Word | Meaning |
|---|---|
| device | the thing being set up |
| installer | the program that holds the credentials (a phone or computer) |
| setup secret | random bits unique to one device, carried out of band (printed code, QR, or the device's own display) |
| verifier record | what the device stores instead of the secret: `w0`, `L`, salt, iteration count |
| datagram | one bounded packet on a transport |
| message | one request or response, carried in one or more datagrams |
| record | a message sealed with an AEAD |
| trial | joining with new credentials while the old ones are still kept |
| commit | the durable decision to replace the old credentials |

## 2. Scope and refused methods

In v1: serial (including USB serial), a BLE GATT bridge, a temporary access
point, and setup codes (typed or QR). A setup code is not a transport: it is how
the secret gets to the installer.

| Method | Verdict | Reason |
|---|---|---|
| any mode without authentication or encryption | refused | there is no "security level 0" |
| credentials in a plaintext web form | refused | readable by anyone on the access point |
| credentials encoded into broadcast traffic | refused | passive listeners can recover them |
| Wi-Fi Protected Setup, PIN or push button | refused | brute-forceable PIN; unauthenticated button window |
| Bluetooth pairing as the security layer | refused | devices with no display or keyboard get unauthenticated pairing; the link is left unpaired and security rests on this protocol |
| a setup code plus unauthenticated ECDH and a MAC | refused | an active attacker can guess the code offline unless it is long |
| Wi-Fi Easy Connect, other vendors' and open provisioning protocols, full smart-home commissioning stacks | later, as separate adapters | not needed for v1; an adapter must not weaken this protocol |

## 3. Layers

```text
 installer machine                              device machine  <->  NetworkJoin port  <->  RAD00 Wi-Fi
   session (handshake, records)                   session              CredentialStore port
     message layer (fragment, retry, dedup)         message layer
       PacketLink (DIO00) ........................ PacketLink
         serial: COBS + CRC over a ByteLink
         BLE:    GATT write / notify            (RAD00 BLE host, or an OS backend)
         SoftAP: one HTTP request per datagram  (RAD00 IP stack, or an OS backend)
```

Every layer above `PacketLink` is **sans-I/O**: it is handed datagrams, commands
and the time, and returns datagrams, events and its next deadline. It owns no
socket, thread, timer or random source. Protocol crates are `no_std + alloc` and
`#![forbid(unsafe_code)]`.

### 3.1 Injected ports

| Port | Gives | Fake |
|---|---|---|
| `PacketLink` (DIO00) | datagrams to one peer | `MemoryPacketLink` with a `fault-plan` |
| `ProvisionListener` | accepted links, each tagged with a `TransportId` | queue of fake links |
| `MonoClock`, `Pacer` (DIO01) | monotonic time | `SimClock` |
| `Entropy` (RAD00 section 3.3, health rules of 7.2) | random bytes or a typed failure | seeded, failing, stuck |
| `CredentialStore` (section 10) | committed credentials and the attempt counter | power-cut store |
| `NetworkJoin` (section 9) | scan, join, stage reports, restore | scripted access point |
| `Indicator` (optional) | "show this code", "identify yourself" | recording fake |
| `PhysicalPresence` | "a person pressed the button" | scripted |

```rust
pub enum TransportId { Serial = 1, BleGatt = 2, SoftApHttp = 3 }

pub trait ProvisionListener {
    type Link: PacketLink;
    fn accept(&mut self, wait: Wait) -> Result<Option<(TransportId, Self::Link)>, LinkError>;
}
```

The `TransportId` comes from the adapter that accepted the link, never from the
wire.

## 4. Transports

A transport adapter is a `PacketLink`. It adds framing and nothing else: no
retransmission, no reordering, no security. A `max_payload` below **20 bytes** is
refused (20 is what the smallest Bluetooth LE attribute MTU leaves).

| Transport | Mapping | Notes |
|---|---|---|
| serial | each datagram, followed by its CRC-32 (IEEE 802.3 polynomial), is COBS encoded and ended by `0x00`; at most 512 payload bytes | bytes that do not decode (boot logs, noise) are discarded up to the next `0x00`; the receive buffer is fixed; a bad CRC drops the datagram and counts it |
| BLE GATT | installer writes a request characteristic; device notifies a response characteristic; one datagram per write or notification | runs over the RAD00 GATT server and central, or an OS backend; no pairing required; a notify before subscribe is lost and recovered by retransmission |
| SoftAP HTTP | `POST /prv/v1`, `application/octet-stream`; the request body is one datagram (at most 1,400 bytes); the response body is zero or one datagram | no other path, no redirects, no forms; a request with an `Origin` header, and any `OPTIONS` request, is refused, and no CORS header is ever sent; an empty body polls for more response datagrams; a link is lost after 30 s without a poll; one link per accepted client, identified by a token in a request header. The **device** issues the token (at least 128 bits from `Entropy`) in the response to the first request that has none. The token is not a security control: it only separates links, and the record layer protects the content |

The temporary access point may be open. If it has a passphrase, that passphrase
is **not** the setup secret: link privacy is extra, never relied on.

**Choice and fallback.** A device may listen on several transports at once and
starts the access point when BLE is absent or fails to start. An installer
prefers serial, then BLE, then SoftAP. Only one session exists at a time. A
`Hello` alone does not take it: up to **two** links may be negotiating, and the
first to send a valid `ShareP`, once its attempt is charged, takes the session.
From then on the other link, and any new one, is answered `Busy` without
disturbing the holder. A
session never moves between transports: reconnecting means a new handshake, then
`GetStatus` by transaction id. Falling back never changes versions or suites,
and never resets an attempt count (section 7 keeps a separate budget for serial).

## 5. Messages

### 5.1 Fragments

Every datagram starts with five bytes:

```text
 0        1     2       3       4
 0x50   | msg_seq (u16, big-endian) | index | count | payload...
```

- `count` is 1 to 255, `index < count`; a message is at most **2,048 bytes**.
  Anything else drops the datagram.
- A fragment with an **empty payload** is dropped (`Malformed`).
- A fragment whose `count` differs from that of the partial message with the
  same `msg_seq` discards the partial message and is dropped (`Malformed`). A
  sender whose payload size changes recovers by its next retransmission.
- The receiver accepts any non-empty split; how a sender cuts is not part of the
  encoding.
- One message is reassembled at a time per link. Fragments may arrive in any
  order. A repeated identical fragment is ignored; a repeated index with
  different bytes discards the partial message. A new `msg_seq` discards it too.
- A partial message older than 5 s is discarded.

### 5.2 Request, response, retransmission

The protocol is strictly request and response. The installer sends requests with
`msg_seq` 0, 1, 2 and so on; the device only answers, with the same `msg_seq`.
There are no unsolicited messages: progress is polled.

- At most one request is outstanding.
- No answer in time: the installer sends the **identical bytes** again (never
  re-sealed), after 1 s, doubling, at most 5 sends in all; handshake messages
  start at 5 s. Then `Timeout(Response)`.
- The device keeps the last request's bytes (or their SHA-256) and its response.
  An identical repeat of the last request is answered with the identical
  response and is **not processed again**.
- A request with a `msg_seq` older than the last, or with the last `msg_seq` but
  different bytes, is dropped and counted as a bad record (`ReplayDetected`).
  Bad records are counted and do not end the session (section 6.3).
- "Last request" advances only for a request that was **accepted** (a valid
  handshake message or a record that opened), so a forged datagram cannot move
  it.
- A session carries at most 10,000 requests.

This gives every transport the same loss, delay, duplication and reordering
behaviour, and keeps it testable once.

### 5.3 Encoding

A message is `type (u8)` followed by a TLV body. A field is
`tag (u8) | length (u16, big-endian) | value`.

Canonical rules; a decoder rejects (`Malformed`) anything that breaks them:

1. tags strictly ascending within a group, so no duplicates;
2. integers are big-endian at their exact declared width;
3. booleans are one byte, `0` or `1`;
4. fixed-size fields have exactly their size; bounded fields are within bounds;
5. no trailing bytes; a length never exceeds what remains;
6. groups nest at most 2 deep, at most 32 fields each;
7. tags `0x00` to `0x7F` are **critical**: an unknown one is rejected. Tags
   `0x80` to `0xFF` are **optional**: an unknown one is skipped (it is still part
   of the authenticated bytes);
8. every required field of the type is present.

For bytes without unknown optional fields, `encode(decode(b)) == b`.
Decoding allocates no more than the input length plus a constant, and checks
every length before using it.

### 5.4 Handshake messages (not sealed)

| Type | Message | Fields (tag: name, size) |
|---|---|---|
| 0x01 | `Hello` | 1: versions, 2 to 16 (u16 each); 2: suites, 2 to 16 (u16 each); 3: installer nonce, 16 |
| 0x02 | `HelloReply` | 1: version, 2; 2: suite, 2; 3: session id, 8; 4: device nonce, 16; 5: salt, 16 to 32; 6: iterations, 4; 7: device versions, 2 to 16; 8: device suites, 2 to 16; 9: code class, 1 |
| 0x03 | `ShareP` | 1: shareP, 65 |
| 0x04 | `ShareV` | 1: shareV, 65; 2: confirmV, 32 |
| 0x05 | `ConfirmP` | 1: confirmP, 32 |
| 0x0F | `Refuse` | 1: error code, 2; 2: retry after seconds, 4 (present only with `RateLimited`) |

The answer to `ConfirmP` is the first sealed response, `Info`. The sizes of the
version and suite lists are in **bytes**; their rules and those of the `Refuse`
fields are in section 20.

`Refuse` is unauthenticated: anyone nearby can forge it. An installer reports it
and may stop or wait; it never changes what it offers or accepts because of one.

### 5.5 Sealed messages

A sealed message is
`0x10 | session id (8) | counter (u64) | ciphertext and tag`. The plaintext is a
message (`type` and body) from the table below.

| Type | Request | Fields | Response |
|---|---|---|---|
| 0x20 | `GetInfo` | none | `Info`: 1: device kind, 1 to 32; 2: firmware version, 1 to 32; 3: capability bits, 4; 4: network state, 1 |
| 0x21 | `Identify` | 1: seconds (at most 30), 1 | `Ok` |
| 0x22 | `Scan` | none | `Ok` |
| 0x23 | `GetScan` | 1: page, 1 | `ScanPage`: 1: state (running, done, failed), 1; 2: page count, 1; 3: entries, a group per network {SSID 0 to 32 bytes, security 1, signal i8} |
| 0x24 | `SetCredentials` | 1: txn id, 16; 2: SSID, 1 to 32 bytes; 3: security, 1; 4: passphrase, 0 to 64 bytes; 5: hidden, 1; 6: required checks, 1 | `Ok` |
| 0x25 | `Apply` | 1: txn id | `Status` |
| 0x26 | `GetStatus` | 1: txn id | `Status`: 1: txn id; 2: phase, 1; 3: stage, 1; 4: error, 2; 5: warnings, 2; 6: detail confidence, 1; 7: seconds until rollback, 2 |
| 0x27 | `Commit` | 1: txn id | `Status` |
| 0x28 | `Abort` | 1: txn id | `Status` |
| 0x29 | `Close` | none | `Ok`, then the session ends |

Any request may instead be answered `Error` (type 0x3F: 1: code, 2). The type
bytes of the responses, the encoding of `ScanPage` entries and every numbered
value are in section 20. SSIDs are arbitrary bytes and are never interpreted as
text by the protocol.

`security` is `Open = 0`, `Wpa2Personal = 1`, `Wpa3Personal = 2`. It is the
**minimum** the device may join with. `Open` requires an empty passphrase; the
others require 8 to 63 printable ASCII bytes, or for WPA2 exactly 64 hexadecimal
digits.

**Padding.** `SetCredentials` carries one more field, tag `0x80`, whose value is
zero bytes, sized so that the whole plaintext (type and body) is **192 bytes**
whatever the SSID and passphrase lengths. The longest fields need 134 bytes, so
the padding always fits. The device rejects a `SetCredentials` of any other
length, or with a non-zero padding byte, as `Malformed`.

`phase` is `Unknown, Staged, Trying, AwaitingCommit, Committed,
RolledBack`. `required checks` bits are `Gateway`, `Dns` and `Reachability`;
association, key handshake and an address are always required.

## 6. Negotiation and SPAKE2+

### 6.1 Versions and suites

v1 is version `1` and suite `1`:

| Part | Choice |
|---|---|
| PAKE | SPAKE2+, `P256-SHA256-HKDF-SHA256-HMAC-SHA256` with the RFC's P-256 `M` and `N` |
| password stretching | PBKDF2-HMAC-SHA-256, 80 bytes of output |
| records | ChaCha20-Poly1305 with keys from HKDF-SHA-256 |

The device picks the highest version and suite both sides list. The installer
checks that the choice is in its own list **and** is the highest common one given
the device's lists. It also refuses a `HelloReply` whose code class differs from
that of the code it was given (16 symbols: class 1; 8 symbols: class 2). Each side has a built-in floor and refuses anything below it
(`UnsupportedVersion`, `UnsupportedSuite`). The installer accepts 1,000 to
100,000 iterations and refuses anything else before computing.

RFC 9383 recommends a memory-hard function. PBKDF2 is used because the setup
secret is random (80 bits, or 40 bits that live only minutes in RAM), so
stretching is not what protects it, and small devices cannot spare the memory.
A later suite may change this.

### 6.2 Roles and derivation

The installer is the **Prover**: it knows the setup secret. The device is the
**Verifier**: it holds only `(w0, L, salt, iterations)`, made when the secret is
generated. SPAKE2+ is augmented: someone who reads the device's storage cannot
pose as an installer without guessing the secret, but can pose as that device.

```text
idProver   = "PRV00 installer"          idVerifier = "PRV00 device"
w0s || w1s = PBKDF2(lv(pw) || lv(idProver) || lv(idVerifier), salt, iterations, 80)
w0 = w0s mod p        w1 = w1s mod p        L = w1*P        (p = group order)
Context    = lv("PRV00-v1") || lv(TransportId as one byte)
             || lv(Hello message) || lv(HelloReply message)
```

`lv(x)` is the RFC's 8-byte little-endian length followed by `x`. `pw` is the
canonical code text of section 11. Messages are the whole reassembled bytes,
type included. The transcript `TT`, `K_main`, both confirmation keys, `confirmP`,
`confirmV` and `K_shared` are **exactly** RFC 9383 sections 3.3 and 3.4.

**To verify against the RFC 9383 text and vectors in #23385.** The details below
were not checked against the RFC text itself, so none is relied on until then:

| Detail | What this spec assumes |
|---|---|
| `M` and `N` | the RFC's P-256 point bytes |
| `K_main` | `Hash(TT)` |
| confirmation keys | `ConfirmationKeys` derived from `K_main` by HKDF: its total length and how it splits into the two keys |
| labels | the HKDF `info` strings for the confirmation keys and `K_shared` |
| MAC inputs | `confirmP` is over `shareV`, `confirmV` is over `shareP` |
| lengths | `lv` prefixes are 8 bytes, little-endian |
| scalars | the range of `x` and `y`, and the reduction giving `w0` and `w1` |

Because `Context` covers both hellos and the transport, stripping a suite,
changing a version, altering a parameter or relaying between transports makes
confirmation fail.

```text
installer                                               device
  Hello  ------------------------------------------------>  armed? not busy?
  <------------------------------------------  HelloReply
  (derive w0, w1; random x)
  ShareP = x*P + w0*M  --------------------------------->  validate; CHARGE ONE ATTEMPT (section 7)
                                                            random y; Z = y*(X - w0*M); V = y*L
  <----------------------------  ShareV = y*P + w0*N, confirmV
  check confirmV, else stop
  ConfirmP  -------------------------------------------->  check confirmP; refund the attempt
  <--------------------------------------  sealed Info
```

- A received share must be a 65-byte uncompressed point on the curve and not the
  identity. A `shareV` equal to the `shareP` sent, and a `shareP` equal to `M`
  or `N`, are refused.
- Checks on a received share that do not use `w0` (length, encoding, on the
  curve, not the identity, not `M` or `N`) come before the charge; failing one
  is `Malformed`, uncharged. Everything that uses `w0` or `L` comes after the
  charge is committed. If `Z` or `V` is then the identity, the charge is kept,
  no `ShareV` is sent, and the answer is `Refuse(AuthFailed)`, as for a wrong
  `ConfirmP`. So a share built from a guess costs one attempt whether or not the
  guess is right.
- Installer side: if `Z` or `V` is the identity for a received `shareV`, the
  installer stops and counts it as a failed confirmation (section 7).
- Scalars are uniform in `[1, p-1]`, fresh per handshake, from `Entropy`.
- Confirmation tags are compared in constant time.
- The device processes nothing but `Hello`, `ShareP` and `ConfirmP` before
  `confirmP` verifies.
- A retransmitted `ShareP` gets the cached `ShareV`; a **different** `ShareP` in
  the same handshake ends it.

### 6.3 Records

```text
k_i2d = HKDF-SHA256(ikm = K_shared, salt = empty, info = "PRV00 v1 installer to device", 32)
k_d2i = HKDF-SHA256(ikm = K_shared, salt = empty, info = "PRV00 v1 device to installer", 32)
nonce = 4 zero bytes || counter (u64, big-endian)
AAD   = 0x10 || session id || counter
```

The sealed `Info` that answers `ConfirmP` is device-to-installer counter 0. The
installer's sealed requests start at counter **1** and rise by exactly 1 per new
record; each response carries the counter of its request. So neither key ever
seals two different plaintexts under one counter. The receiver opens the record first
and advances its counter only after the tag verifies. A record with a bad tag,
wrong session id or unexpected counter is dropped and counted, changing nothing.
It **never ends the session**, whatever the number: anyone who can reach the link
could otherwise end another person's session. A dropped record does not refresh
the idle timer, so the 2 minute idle limit, the 15 minute total and the request
cap bound a flood. Identical retransmissions are handled by
section 5.2 before this layer and never open a record twice.

Keys, `x`, `y`, `w1` and `K_shared` are zeroized when the session or handshake
ends, however it ends. A session ends on `Close`, link loss, 2 minutes idle, 15
minutes in total, or reboot. Keys are never stored or resumed.

## 7. Arming and attempt limits

The device answers a handshake only while its **window** is open.

| Device | A window opens on |
|---|---|
| no committed credentials, static code | a button press; power-on too only in a build that enables that convenience option |
| no committed credentials, per-arming code | a button press |
| has committed credentials | a button press only; never anything heard over a transport |

There are two **attempt budgets**: one for serial, which needs physical access,
and one shared by the radio transports (BLE and SoftAP). Each has its own stored
`failed` count, delay, 10 minutes, 3 attempts and 30-minute limit (section 8.2).
The serial budget applies only where the adapter's link is wired. A serial port
reached through any radio bridge is tagged with a radio `TransportId` and uses
the radio budget.

A window lasts 10 minutes (after its delay, below) and allows each budget **3**
handshakes that reach `ShareP` without a verified `ConfirmP`. A spent budget is
closed: its transports are answered `Refuse(NotArmed)`. The window closes when no
budget is left. Arming again changes nothing for a budget that is still open; it
opens a closed budget again, with its delay, so a long radio delay never keeps
serial shut.

Sending `confirmV` lets the other side test one guess offline without ever
replying. So the attempt is charged **before** `ShareV` leaves:

1. write `failed = failed + 1`, for that transport's budget, to the credential
   store and read it back;
2. if that fails, answer `StorageFailed` and send nothing else;
3. only then compute and send `ShareV`;
4. when `ConfirmP` verifies, write `failed = 0` for both budgets.

If that last write fails, the session still opens (the installer has proved the
secret), and the count stays conservative: the stored value and the window's
count of 3 both keep the charge.

**Delay.** When arming finds a budget's `failed` at 3 or more, that budget begins
with a delay of `min(2^(failed-2), 3600)` seconds, and its 10 minutes start when that
delay ends:

```text
 arm --> delay d (0 if failed < 3, at most 3600 s) --> 10 minute window
         ShareP: RateLimited, nothing charged          ShareP accepted
```

`failed` saturates at 255; the exponent is clamped before shifting.

The delay runs once per window, before its first `ShareP` is accepted; charges
made inside the window add no further delay until the next arming. A `ShareP`
during the delay is answered `Refuse(RateLimited)` with the seconds left. Only
the count is stored, never a deadline: after a reboot the next arming runs the
whole delay again. So however large `failed` is, an armed device that nobody
else is using accepts a correct code within delay plus window (PRV-P35). A
factory reset clears the count.

The remaining delay discloses roughly how many attempts have failed; this is
accepted (decision 20).

The installer also limits itself: after 3 failed confirmations with one device it
stops until the person acts, so a fake device gets at most one guess per attempt
and not many of them. A failure on a **different** device (two can show the same
discriminator) does not count toward those 3. Across all devices, one code gets
at most 9 failed confirmations before the person must act, so a fake that changes
its address gains little.

A button press that arms is an **edge**: the button must have been seen released
first. A stuck or held button arms nothing further.

Residual: an attacker in range can spend attempts and delay the owner. A
continuous `Hello` flood, or holding the transport's connection slots, still
delays the owner. While an attacker keeps spending attempts in every window, the
owner is kept out of the transports that share that attacker's budget. The
button, the physical reset and, where present, the serial budget remain.

## 8. State machines

The device has three independent parts, so that losing a session does not lose a
join in progress.

### 8.1 Device: window and session

| State | Event | Next | Does |
|---|---|---|---|
| Closed | arming (section 7) | Armed | starts listening and advertising; starts the delay if one is due |
| Closed | `Hello` | Closed | `Refuse(NotArmed)` |
| Armed, Negotiating | `Hello` with a common version and suite, fewer than two links negotiating | Negotiating | chooses session id and nonce for that link |
| Negotiating | `Hello` on a third link | Negotiating | it replaces the link that has waited longest without a `ShareP`; that link's state is zeroized |
| Negotiating | `ShareP` while the delay runs | Armed for that link | `Refuse(RateLimited)`; nothing charged |
| Negotiating | the first valid `ShareP`, delay over, attempt charged | Confirming | that link takes the session; sends `ShareV`; the other link is answered `Busy` |
| Negotiating (other link) | the session is taken | Armed for that link | state zeroized |
| Negotiating | valid `ShareP`, charged, `Z` or `V` identity | Armed | `Refuse(AuthFailed)`; charge kept; keys zeroized |
| Negotiating | share failing a check that does not use `w0`, any other message, or 30 s | Armed for that link | a failing share gets `Refuse(Malformed)`, nothing charged; that link's handshake state zeroized |
| Confirming | `ConfirmP` verifies | Open | refunds, sends `Info` |
| Confirming | wrong tag, other message, 30 s | Armed | `Refuse(AuthFailed)` or nothing; keys zeroized |
| Confirming, Open | another link's `Hello` or `ShareP` | unchanged | `Refuse(Busy)` to that link |
| Open | `Close`, link loss, limits | Armed (Closed if the window expired) | keys zeroized |
| Armed, Negotiating, Confirming, Open | `ClockFault` | Closed | keys zeroized |
| any but Closed | every budget's delay and window have run, with no open session, and no txn `Trying`, `AwaitingCommit` or ended less than 2 minutes ago; or 30 minutes since the last delay ended, whatever the txn | Closed | stops advertising; an open session runs to its own limits |
| Armed | third charged attempt of a budget in this window not refunded, during a txn or not | Closed if no budget is left, else Armed | that budget's transports are refused |

An unauthenticated link that sends nothing for 30 s is closed; at most two are
held. An open session outlives the window that admitted it, up to its own limits. `Negotiating` is held per link; the other states belong to the one session.

### 8.2 Device: network

| State | Event | Next | Does |
|---|---|---|---|
| Idle | `Scan` | Scanning | `NetworkJoin::scan`; 15 s |
| Scanning | done or failed | Idle | at most 64 entries |
| Idle, Scanning | `SetCredentials` | Staged | holds the candidate **in memory only** |
| Staged | `SetCredentials`, same txn and bytes | Staged | `Ok` |
| Staged | `SetCredentials`, same txn, other bytes | Staged | `Error(Conflict)` |
| Staged | `SetCredentials` with another txn | Staged | replaces and zeroizes the earlier candidate; `Ok` |
| Staged | `Scan` | Staged | `Error(Busy)` |
| Staged | the session ends, or 120 s without `Apply` | Idle | candidate zeroized |
| Staged | `Apply` | Trying | leaves the old network, joins the new |
| Trying | `Apply` or `SetCredentials`, same txn | Trying | reports status; nothing is restarted |
| Trying, AwaitingCommit | another txn | unchanged | `Error(Busy)` |
| Trying | all required checks pass | AwaitingCommit | starts the 120 s commit fail-safe |
| Trying | a required stage fails or times out | RollingBack | keeps the typed reason |
| AwaitingCommit | `LinkLost` from the network, or a required check regresses | RollingBack | keeps the typed reason |
| AwaitingCommit | `Commit`, and association and the required checks still pass | Committing | writes the store |
| AwaitingCommit | `Commit`, and the re-check fails | RollingBack | nothing written |
| Committing | store verified | Idle (committed) | `Committed`; keeps `txn id` in the record |
| Committing | store failed; the new slot is erased and the old record verified current | RollingBack | `StorageFailed` |
| Committing | store failed and that cannot be verified | Idle (storage fault) | phase `Unknown`, error `StorageCorrupt`; restores the old network it holds; refuses `SetCredentials` until the store next opens `Current` after a reboot, or a physical reset |
| Staged, Trying, AwaitingCommit | `Abort`, or fail-safe expires | RollingBack | |
| RollingBack | old network restored, or none existed | Idle | `RolledBack(reason)` |
| RollingBack | old network unreachable | Idle | `RolledBack(reason)`, warning `RestoreFailed`; old credentials kept and retried |

`Commit` for the txn already in the committed record answers `Committed` again.
`Commit` in any other state answers `Error(NotReady)`. `Abort` after a commit
answers `Error(AlreadyCommitted)`. Losing the installer's session discards a
`Staged` candidate and changes nothing once `Trying` has begun. A reboot in
any state before the store write completes starts with the last committed
credentials, or none.

While a txn is `Trying` or `AwaitingCommit`, and for 2 minutes after it ends
(committed or rolled back), the window stays open, so the installer can reconnect
and ask. The attempt limits of section 7 still apply. The third unrefunded
charge of a budget closes the window to that budget even during a txn (with no
other budget in use, the fail-safe then rolls back). An
extension admits no more than the window's remaining attempts, and a window
never lasts beyond 30 minutes after its delay ends.

### 8.3 Installer

`Idle → Connecting → Negotiating → Authenticating → Ready ⇄ Scanning →
Sending → Trying → ReadyToCommit → Committing → Done`.

The installer takes each txn id from `Entropy`. If that fails it sends nothing:
`Failed(EntropyFailed)`.

The caller drives `set_credentials`, `apply`, `commit`, `abort` and `cancel`; the
machine never commits by itself. Every operation ends in **exactly one**
outcome:

| Outcome | When |
|---|---|
| `Committed` | the device said `Committed` |
| `RolledBack(reason)` | the device said so |
| `Failed(error)` | this txn's credentials are not in force |
| `Cancelled` | cancelled before `Apply`, or an `Abort` was answered `RolledBack` |
| `InDoubt(txn)` | `Apply` or `Commit` was sent and no answer settles it |

An `InDoubt` operation is resolved only by a new session and `GetStatus(txn)`:
`Committed`, `AwaitingCommit` (the caller may commit or abort), `Trying`, or
`Unknown`. `Unknown` means the device neither holds that txn nor will commit it:
it was never committed, or a later commit replaced it. The outcome is
`Failed(NotCurrent)`. The one exception is `Unknown` with error
`StorageCorrupt`: the device cannot say which record it holds, and the outcome
stays `InDoubt(txn)`. The machine never re-applies or re-commits on its own.

A `Status` of `Trying` or `AwaitingCommit` in answer to `Commit` settles
nothing: the installer polls `GetStatus` until `Committed`, `RolledBack` or
`Unknown`; `Error(NotReady)` to `Commit` is resolved the same way.

A response that opens but does not decode (section 20), or whose type does not
answer the request, settles nothing. Before `Apply` the outcome is
`Failed(Malformed)`; after `Apply` or `Commit` it is `InDoubt(txn)`. It is never
read as `Committed` or `RolledBack`.

### 8.4 Timeouts

All on the injected monotonic clock. Each wait is also bounded by a count.

| Wait | Limit |
|---|---|
| window | its delay (0 to 3600 s), then 10 min; kept open for a txn, never beyond 30 min after the delay |
| staged candidate without `Apply` | 120 s |
| handshake (first `Hello` to verified `ConfirmP`) | 30 s |
| session idle / total | 2 min / 15 min |
| reassembly | 5 s |
| scan | 15 s |
| associate / key handshake / address | 15 s / 10 s / 20 s |
| gateway / DNS / reachability | 5 s / 10 s / 10 s |
| commit fail-safe | 120 s |
| restore old network | 30 s, then retried with back-off up to 5 min |

A clock that jumps forward only makes things expire early: the window closes,
the trial rolls back. Nothing is ever extended. No tick value is persisted.

A clock that **stops** would stop every limit. If it has not advanced across
1,000 consecutive polls, the device reports `ClockFault`: the window closes, a
trial is rolled back and handshakes are refused. When the clock advances again a
new arming is needed. The host paces its polls (`Pacer`). Only polls that follow
a `Pacer` wait of at least one clock tick count toward the 1,000. A call caused
by a received datagram or a command never counts and never resets the count.

## 9. `NetworkJoin`

```rust
pub trait NetworkJoin {
    fn start_scan(&mut self) -> Result<(), JoinError>;
    fn begin(&mut self, candidate: &Credentials, checks: Checks) -> Result<(), JoinError>;
    fn restore(&mut self, committed: Option<&Credentials>) -> Result<(), JoinError>;
    fn leave(&mut self) -> Result<(), JoinError>;
    /// Scan results, stage progress, link loss. Never blocks past `wait`.
    fn next_event(&mut self, wait: Wait) -> Result<Option<JoinEvent>, JoinError>;
}
```

Stages, in order: `Associate, KeyHandshake, Address, Gateway, Dns,
Reachability`. It is implemented over `WifiStation` / `WifiFullMacPort`
(RAD00) and an IP stack, or over an operating system's network service. An
adapter passes SSID and passphrase as values, never through a shell or a command
line. It joins at the requested security or higher, never lower, and reports the
level actually negotiated (RAD-F5, RAD-P8).

**The network and the result.** The radio port (RAD02) names a network by its
SSID **and the `hidden` flag** (`NetworkId`), so a hidden network is joined as
one. It ends every accepted join in exactly one of `Joined` or
`JoinFailed { reason, confidence }`. The reasons are those of section 12 that a
join can give: `NetworkNotFound`, `WrongCredentials`,
`SecurityModeUnsupported`, `ApRejected`, `ApCapacity` and `WeakSignal`.
A join whose security result is **Unknown** or below the minimum, or a WPA3 join
without protected management frames, is `JoinFailed`
(`SecurityModeUnsupported`), and **the link is never up**: no frame and no
address configuration passes over it.

**Only the credential store persists credentials** (PRV-P21). Neither the
operating system's network service nor a vendor radio driver may keep a
candidate or a committed credential; an adapter configures that off, and where it
cannot, it is not used.

A captive portal or a filtered network is not a failure unless `Reachability`
was required: it is the warning `NoInternet` or `CaptivePortalSuspected`.
`WrongCredentials` is often inferred from a handshake that merely timed out; the
error carries a confidence of `Reported` or `Inferred`.

## 10. Credential store

The store holds two records: **configuration** (empty, or SSID, security,
passphrase, hidden flag, last txn id) and **attempts** (`failed` for serial and
`failed` for radio; an empty record means both are 0). The verifier record is
factory data, read-only here.

**This section depends on [RAD02](RAD02-radio-chip-ports.md) section 6.4**, the
rotating store. That section alone defines slots, record layout, integrity, the
erase rules, write, recovery, format, reset and outcomes. Its integrity check
detects accidental corruption only, not authenticity; an implementation may use
a stronger check. This section adds only PRV00's policy. Neither store is a
replay-ceiling table, so that profile's rule that a sender with no entry is
refused does not apply here.

| Store | `keep_fallback` | Slots | Why |
|---|---|---|---|
| configuration | false | at least 3 | a superseded passphrase never stays at rest and never becomes current again after a sealed commit (PRV-P26) |
| attempts | true | at least 4 | losing the count is worse than seeing one a step old |

Each store has its own region. Payloads are bounded (512 bytes), zeroized in
memory, and never printed. The cost of no configuration fallback: a current
configuration slot that later fails reads `Corrupt` or `Unknown`, and needs a
physical reset.

**Outcomes of a configuration write** (RAD02 6.4.8):

| Store outcome | Device | Installer |
|---|---|---|
| `Committed { sealed: true }` | `Committed` | `Committed` |
| `Committed { sealed: false }` | `Committed`; the storage fault is reported locally; an older record may still be at rest until a later open seals and, if the new slot is lost before then, could become current again (RAD02 6.4.10); the device reopens the store at once to seal | `Committed` |
| `Failed`, `Full` | `StorageFailed` or `StorageFull`; the previous record is current; rolls back | `RolledBack` |
| `Unknown` | phase `Unknown`, error `StorageCorrupt` | `InDoubt(txn)` |
| `Closed` | no flash operation; the adapter reopens (same 3-open rule) and retries once; if still not writable, `StorageFailed`, rolls back | `RolledBack` |

**Open.** A configuration store that opens `Unformatted`, `Corrupt` or
`Unknown` gives no credentials and is reported as `StorageCorrupt`; it is never
read as empty. A configuration open that returns `Unknown` is repeated, up to 3
opens in all, before `StorageCorrupt` is reported.

**Attempts.** The attempts store is not under the counter-region profile of
RAD02 §6.4.11: it is reset and formatted by a physical reset as stated here. It
follows the attempt-counts profile of that section and no part of the
counter-region or replay-ceiling profiles:

- A charge counts only once the store returns `Committed { sealed: true }`; on
  any other outcome no `ShareV` is sent.
- After any charge or refund outcome other than `Committed { sealed: true }`,
  `Failed` or `Full`, the adapter reopens the store under the rule below before
  the next charge.
- An open that returns `Unknown` or `sealed: false` is repeated, up to 3 opens
  in all. A store that then does not open `Current` with `sealed: true` is not
  open, and handshakes are refused. A `ReadFailed` slot is **unreadable** in
  RAD02's sense and may be transient.
- If an open reports `recovered: true`, each budget's count is that record's
  `failed` plus 1, and the +1 is committed before the adapter reports the store
  open (`Committed { sealed: true }`, else the store is not open). The doubt
  flag keeps this obligation across a power cut. So a lost newest record never
  lowers a count.

**Factory and physical reset** use RAD02 6.4.6. A physical reset always acts on
both stores, and for each: reset (write the empty record) if it opens
`Current`; format if no slot reads valid (`Unformatted` or `Corrupt`); forced
reset if it stays `Unknown`. A store with a valid slot is never formatted.

A physical reset is done, and reported done, only when a write of each store
has returned `Committed { sealed: true }`; until then the device repeats, as
RAD02 6.4.6 says, a bounded number of times per request. A store that never
gets there is reported as not wiped, never as done, and the request is kept
while the device stays powered. After a forced reset, an open that answers
`Current` with `sealed: true` is not that proof. The device has no place
outside these stores to keep the request, so if power is cut before the report
of done, the person makes the physical reset again, whatever the stores then
open as. While a physical reset is pending and not done, the device does not
arm.

So a new device is made usable in one of two ways, both supported: a factory
format step, or a physical reset at first use. Neither a blank store nor an
interrupted format bricks the device, because the physical reset formats it
again. `Unformatted`, `Corrupt` and `Unknown` are reported, never guessed at.

Encryption at rest and protection against restoring an old flash image are not
provided by this brick; both are platform properties and are reported
`not-live` where absent.

## 11. Setup codes

The secret is unique per device and random. It is written as Crockford base32
(digits and capitals, no I, L, O, U).

| Class | Secret | Text | Allowed use |
|---|---|---|---|
| 1, static | 80 bits | 16 symbols + 2 check | printed label, QR |
| 2, per arming | 40 bits | 8 symbols + 2 check | only generated at arming, shown by the device, verifier held in memory only; never on a label |

A static short code is refused.

`pw` is the 16 or 8 secret symbols in upper case. Typed input is normalised:
spaces and hyphens removed, letters upper-cased, `O` to `0`, `I` and `L` to `1`.
The two check symbols are a Reed–Solomon code over GF(32) (field polynomial
`x^5 + x^2 + 1`, generator `(x - a)(x - a^2)`), so any one or two wrong symbols,
including a swap, are detected before any attempt is spent.

**QR payload:** `PRV1:` followed by base32 of
`version (1 byte = 1) | transports (1 byte bitmap) | discriminator (u16) |
secret (10 bytes)` — 23 symbols (3 zero pad bits, checked) plus 2 check symbols.
All characters fit the QR alphanumeric mode. The discriminator is random and only
helps pick the right device from an advertisement; it proves nothing. A decoder
rejects a wrong prefix, version, length, pad bit or check.

A static discriminator sent in advertisements is a **tracking identifier** while
the device is armed: anyone in range can recognise the same device again. It is
advertised only while armed.

A label or QR is a secret: anyone who photographs it can set the device up
during a window. It cannot open a window.

## 12. Errors

Errors are numbers on the wire (section 20.3) and typed values in code; callers
own all words. No error carries an SSID, passphrase, code, key or received
bytes.

| Range | Errors |
|---|---|
| protocol | `UnsupportedVersion, UnsupportedSuite, Malformed, TooLarge, NotArmed, Busy, RateLimited, AuthFailed, ReplayDetected, SessionExpired, Conflict, NotReady, AlreadyCommitted, NotCurrent` |
| network | `NetworkNotFound, WrongCredentials, SecurityModeUnsupported, ApRejected, ApCapacity, WeakSignal, AddressTimeout, AddressRefused, AddressConflict, NoGateway, DnsFailed, Unreachable, LinkLost` |
| platform | `StorageFailed, StorageCorrupt, StorageFull, RadioFault, EntropyFailed, ClockFault, Internal` |
| flow | `Cancelled, Timeout(stage)` |
| warnings | `NoInternet, CaptivePortalSuspected, WeakSignal, RestoreFailed` |

`NoInternet` alone is never a failure unless the installer required
reachability: networks with no internet are legitimate.

## 13. Resource bounds

| Resource | Limit |
|---|---|
| message | 2,048 bytes |
| reassembly buffers per link | 1 |
| unauthenticated links held | 2 |
| sessions | 1 (taken at a charged `ShareP`) |
| links negotiating | 2 |
| scan entries kept / per page | 64 / 16 |
| requests per session | 10,000 |
| dropped records | counted (saturating); never end a session |
| trace entries | bounded ring; never secrets |

## 14. Fault matrix

Each row is tested twice with fakes: **handling** while the fault is on, and
**recovery** after it clears. A script fault that never fires fails the test
(AIR-F4). Radio rows also run on the simulated air (RAD01).

### 14.1 Transport and message layer

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-T1 | drop any one datagram, request or response | retransmit; request processed once | operation completes |
| PF-T2 | drop everything | `Timeout(Response)` after 5 sends | a new link and session work |
| PF-T3 | delay past a retransmission | late duplicate ignored; one effect | next request answered |
| PF-T4 | reorder fragments and messages | reassembled, or old `msg_seq` dropped | completes |
| PF-T5 | duplicate a datagram | ignored; cached response for a repeated request | completes |
| PF-T6 | corrupt or truncate a datagram | CRC, TLV or tag rejects; no state change | retransmission succeeds |
| PF-T7 | disconnect at every fragment boundary | partial input discarded | reconnect, handshake, `GetStatus` |
| PF-T8 | payload size 20; payload size changing mid-session | correct fragments, or link refused below 20 | completes |
| PF-T9 | serial garbage, missing delimiter, endless frame | discarded to next delimiter; fixed buffer | next frame decodes |
| PF-T10 | SoftAP client drops while the device joins | join continues; report kept | client returns, handshakes, `GetStatus` |
| PF-T11 | notify before subscribe; stale or second central | lost datagram retransmitted; once a session is taken, the second gets `Busy` | first unaffected |
| PF-T12 | SoftAP request with an `Origin` header, or `OPTIONS`; a client that stops polling | refused, with no CORS header and no state change; link lost after 30 s | a native client's requests work; reconnect and handshake |

### 14.2 Records and encoding

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-R1 | replay an earlier record, this session | dropped, no effect | next request works |
| PF-R2 | replay a record from an earlier session | tag or session id fails | session continues |
| PF-R3 | reflect a record back to its sender | wrong direction key; dropped | continues |
| PF-R4 | skip or repeat a counter with new bytes | dropped as `ReplayDetected`; no state change | next good request works |
| PF-R5 | 1,000 bad records, alone and between good ones | each dropped and counted; session and keys intact; idle timer not refreshed | the next good request works |
| PF-R6 | unknown critical tag, bad order, wrong size, trailing byte, oversize | `Malformed` or `TooLarge`; no state change | a good message works |
| PF-R7 | unknown optional tag | skipped, still authenticated | completes |
| PF-R8 | an unassigned type, number or reserved bit, in either direction | `Malformed`; no state change; the installer settles nothing on it (8.3) | a message with assigned values works |

### 14.3 Key exchange and arming

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-K1 | wrong code | `AuthFailed`; attempt stays charged | right code works; count returns to 0 |
| PF-K2 | 3 aborts after receiving `ShareV` | window closes; each was charged | a button press arms; the delay of section 7 runs; the right code then works within the window |
| PF-K3 | power cut just before, during and after the attempt write | `ShareV` never leaves unless the charge is durable | restart; delay applies; then works |
| PF-K4 | off-curve, identity, wrong-length or `M`/`N` share | `Malformed`, uncharged, nothing derived | fresh handshake works |
| PF-K5 | reflected share or confirmation | abort | fresh handshake works |
| PF-K6 | downgrade: strip or change a version, suite, salt, iteration count; relay across transports | confirmation fails, or refused by the floor or highest-common check | direct handshake works |
| PF-K7 | hostile iteration count (0, 2^32-1) | refused before computing | a real device works |
| PF-K8 | replayed `ShareP` or `ConfirmP` from an old handshake | confirmation fails | fresh handshake works |
| PF-K9 | handshake abandoned at each step | ends at 30 s, keys zeroized | next handshake works |
| PF-K10 | forged `Refuse`, forged `HelloReply` | handshake fails; installer offers nothing weaker | real exchange works |
| PF-K11 | handshake while not armed; arming requests over a transport | `NotArmed` | button opens the window |
| PF-K12 | two devices with the same discriminator; the code tried on the wrong one | `AuthFailed` there; it does not count toward the installer's 3 for the right device | the right device accepts the code |
| PF-K13 | button stuck or held, also from power-on | arms at most once, only after a release was seen | release and press arms |
| PF-K14 | the refund write (`failed = 0`) fails | session opens; the charge stays counted | a later successful handshake clears it |
| PF-K15 | `HelloReply` with a code class other than the code's | installer refuses before deriving anything | the matching device works |
| PF-K16 | a continuous `Hello` flood on many links | a third `Hello` replaces the longest-waiting link, whose state is zeroized; at most two are held | the flood stops; the owner's handshake completes |
| PF-K17 | a radio attacker spends every radio attempt, window after window | radio is delayed or closed; the serial budget is untouched | the owner arms and the right code is accepted over serial |
| PF-K18 | share equal to `w0*M`, for the right and for a wrong `w0` | charged in both, the same outcome class: a charged failed attempt. The right `w0` gets `Refuse(AuthFailed)` and no `ShareV`; a wrong one gets `ShareV` and fails at `ConfirmP`; each share tests one guess for one attempt | a later right code works and clears the count |

### 14.4 Machines

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-M1 | every request in every state | table of section 8, else typed error | state unchanged, continue |
| PF-M2 | `Apply` twice; `Commit` twice; lost response of each | one join, one commit | status agrees |
| PF-M3 | second installer at every state | both may negotiate; after the first charged `ShareP`, `Busy` | it succeeds after the first ends |
| PF-M4 | cancel at each step | `Cancelled` or `InDoubt`, one outcome | old or new configuration, then a new run works |
| PF-M5 | no `Commit` | rolled back at 120 s | new txn works |
| PF-M6 | session lost in `AwaitingCommit` | fail-safe keeps running | reconnect and commit in time, or rolled back |
| PF-M7 | session lost, or no `Apply` for 120 s, in `Staged`; a second txn; `Scan` while staged | candidate zeroized; replaced; `Error(Busy)` | a new `SetCredentials` is applied |
| PF-M8 | network link lost, or a required check regresses, in `AwaitingCommit`, also just as `Commit` arrives | rolled back; nothing written | retry works |
| PF-M9 | three failed radio handshakes while a txn is `AwaitingCommit`; txns started back to back to hold the window | the radio budget closes on the third charge, the window at 30 minutes; without a commit the fail-safe rolls back | a button press arms; the right code works |

### 14.5 Air, radio and access point (RAD01 or scripted `NetworkJoin`)

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-N1 | loss, interference, collisions, partition on the BLE or Wi-Fi channel | retransmit or typed timeout | heal: completes |
| PF-N2 | network absent; passphrase wrong | `NetworkNotFound`; `WrongCredentials` | old network restored; correct input joins |
| PF-N3 | forged deauthentication; access point moves channel or reboots | `LinkLost` or stage error; rollback | retry works |
| PF-N4 | access point offers weaker security than asked; the result is unknown; WPA3 without protected management frames | `JoinFailed` (`SecurityModeUnsupported`); link never up | a matching one joins |
| PF-N5 | radio or firmware reset at each stage | `RadioFault`; epoch ends; rollback | radio reinitialised; old network restored |
| PF-N6 | device's own access point and join share one radio, channel forced to change | client may drop (PF-T10) | report collected later |
| PF-N7 | old network gone when rolling back | `RestoreFailed`; credentials kept | retried; returns when the network does |

### 14.6 Addressing and reachability

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-I1 | no address offer; refusal; conflict | `AddressTimeout`, `AddressRefused`, `AddressConflict` | rollback; retry works |
| PF-I2 | no gateway; DNS fails | typed stage error if required, else warning | retry works |
| PF-I3 | captive portal; no internet | warning, or `Unreachable` if required | commit or retry |

### 14.7 Storage, power, clock and entropy

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-S1 | power cut at every write and erase step of commit | old or new configuration, never a mix, never none when one existed; after rare cut combinations `Unknown` (`StorageCorrupt`) | boots and joins; from `Unknown`, a later open or a physical reset |
| PF-S2 | power cut at every step of a physical reset of a healthy device | each store holds its old record or the empty one; older credentials never return | reset again completes |
| PF-S3 | write failure; store full; read-back mismatch; `sync` fails | `StorageFailed` or `StorageFull`; previous record verified current, else `Unknown` | retry after clearing works |
| PF-S4 | corrupt one slot; corrupt all slots; a slot that fails to read | configuration with a failed current slot: `StorageCorrupt`; attempts recover the fallback and add 1; no valid slot: handshakes refused | physical reset, then provisioning works |
| PF-S5 | reset of the device in every machine state | last committed or none; no live keys or codes | provisioning restarts |
| PF-S6 | blank store; power cut at every step of a factory format or of a first-use physical reset | `Unformatted`, `Corrupt` or the complete empty record; a blank store is never read as empty or as `failed = 0` | repeat the factory format or the physical reset, then provisioning works |
| PF-S7 | weak new slot (reads back, later reads differently), with a power cut at every scrub step | configuration: `StorageCorrupt`, never an older record; attempts: the fallback survives and 1 is added | physical reset; attempts continue |
| PF-S8 | erasing an old slot fails after the new record verified | committed with `sealed: false`; the fault is reported | a later open seals |
| PF-S9 | a commit fails and the erase or the check of the old record fails too | phase `Unknown`, `StorageCorrupt`; installer `InDoubt` | a later open decides, or a physical reset |
| PF-S10 | an older flash image of the store is restored | not detected by this brick; anti-rollback reported `not-live` | factory reset; a platform with a rollback counter may report it live |
| PF-S11 | power cut between a configuration commit point and the erase of the older slots | the next open rewrites the current record, erases every other slot, then seals | only the new record remains at rest |
| PF-S12 | an attempts slot fails to read at open, once or persistently; power cut between the scrub and the +1 | up to 3 opens while `Unknown` or unsealed; after `recovered: true` each count plus 1 is committed before the store is open, never a lower count; `Unknown` refuses handshakes | a verified code clears the counts |
| PF-C1 | clock jumps forward at every wait | early expiry, rollback, window closed | new run works |
| PF-C2 | clock stops, with and without datagram traffic | after 1,000 counted polls `ClockFault`: window closed, trial rolled back, handshakes refused; traffic neither counts nor resets; every retry loop also ends by count | clock resumes, arm again, works |
| PF-C3 | entropy fails or repeats | no session id, share or code is produced; `EntropyFailed` | healthy source after reopen works |
| PF-C4 | installer entropy fails for the txn id | nothing is sent; `Failed(EntropyFailed)` | healthy source: a new run works |

### 14.8 Setup payload

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| PF-Q1 | any 1 or 2 symbol errors, swaps, truncation, wrong prefix or version | rejected, no attempt spent | correct code accepted |

## 15. Properties

Each is a test with a `cfg(test)` mutant in the crate that must make it fail.

| Id | Property | Mutant it must kill |
|---|---|---|
| PRV-P1 | `decode(encode(v)) == v`, and canonical bytes re-encode identically | accepts unordered tags |
| PRV-P2 | no input makes a decoder panic, over-read or over-allocate | trusts a length field |
| PRV-P3 | unknown critical tags rejected, unknown optional skipped | treats all unknown as optional |
| PRV-P4 | reassembly yields the sent message for any order and duplication, else nothing | accepts a conflicting fragment |
| PRV-P5 | a request is processed at most once | reprocesses a retransmission |
| PRV-P6 | retransmitted bytes are identical | reseals on retry |
| PRV-P7 | SPAKE2+ matches the RFC 9383 test vectors | swaps `M` and `N` |
| PRV-P7b | published PRV00 vectors, from code text through `K_shared`, `k_i2d`, `k_d2i` and the first record, match, and are cross-checked against an independent implementation | an `idProver` or a `Context` field changed on both sides |
| PRV-P8 | invalid and reflected shares never reach key derivation | curve check skipped |
| PRV-P9 | equal keys only with the same secret, hellos and transport | transport left out of `Context` |
| PRV-P10 | the chosen version and suite is the highest common one and at or above the floor | installer skips the check |
| PRV-P11 | iterations outside bounds are refused before PBKDF2 | no upper bound |
| PRV-P12 | `ShareV` is sent only after the attempt is durably charged | charges on failed `ConfirmP`; identity check on `Z` before the charge |
| PRV-P13 | guesses answered per budget per window and per persisted delay never exceed the limit, across reboots and power cuts | counter in memory |
| PRV-P14 | the device sends no sealed data before `confirmP` verifies | `Info` sent with `ShareV` |
| PRV-P15 | each (key, nonce) seals one plaintext | installer requests start at counter 0 while `Info` also uses it on the device key, or a response is resealed |
| PRV-P16 | a replayed, reflected or altered record changes nothing | counter advanced before the tag check; one key for both directions |
| PRV-P17 | keys and code buffers are zeroized on every exit | kept on the error path |
| PRV-P18 | at most one session, taken by the first valid and charged `ShareP`; others are refused without disturbing it | a `Hello` alone takes it; a second `ShareP` replaces the first; two idle links keep a third `Hello` out |
| PRV-P19 | nothing heard on a transport opens a window | `Hello` arms a provisioned device |
| PRV-P20 | at most one commit per txn; `Apply` is idempotent | rejoins on duplicate `Apply` |
| PRV-P21 | no candidate is persisted before `Commit`, and no operating system or vendor driver persists any credential | store written at `Apply`; the system profile is saved |
| PRV-P22 | without a `Commit` in time, the old configuration is restored | timer reset by any request |
| PRV-P23 | every operation ends with exactly one outcome | outcome repeated on a late reply |
| PRV-P24 | an unanswered `Commit` is `InDoubt` and nothing is retried across sessions | re-applies automatically |
| PRV-P25 | after a power cut at any store step the configuration is old or new | overwrites the current slot |
| PRV-P26 | neither a factory reset nor a commit lets older credentials return: every older configuration slot is erased once the commit is sealed; an unsealed commit is reported and sealed by a later open (PF-S8, PF-S11), and until then losing the new slot could make the older record current again (RAD02 6.4.10) | erases the newest slot first; keeps the superseded configuration |
| PRV-P27 | blank or corrupt storage is never read as empty | bad checksum treated as blank; blank read as empty |
| PRV-P28 | the join is never weaker than the requested security, and a failed security result never brings the link up | falls back to WPA2; `Unknown` accepted; WPA3 without protected management frames accepted |
| PRV-P29 | every wait ends by its deadline and count | unbounded retry |
| PRV-P30 | a forward clock jump never extends a window or the fail-safe | jump treated as time not passed, restarting the timer |
| PRV-P31 | no secret, SSID or passphrase appears in any error, `Debug` text, trace or unauthenticated byte | derived `Debug` |
| PRV-P32 | every 1 or 2 symbol error in a code is detected | one check symbol |
| PRV-P33 | a static short code cannot be constructed or accepted | class 2 accepted from a label |
| PRV-P34 | with faults ended and an honest installer present, every run reaches `Committed` | a stuck state after reset |
| PRV-P35 | for every value of `failed`, an armed device accepts a correct code within delay plus window | the delay counted inside the 10 minutes |
| PRV-P36 | unformatted or corrupt attempts storage refuses handshakes and never reads as `failed = 0` | blank attempts read as zero |
| PRV-P37 | a staged candidate is zeroized when its session ends or after 120 s | candidate kept across sessions |
| PRV-P38 | the configuration store runs with `keep_fallback` false and the attempts store with `keep_fallback` true | attempts store opened without a fallback; configuration keeps one |
| PRV-P39 | every `SetCredentials` plaintext is 192 bytes, independent of the SSID and passphrase lengths | padding omitted or computed from the passphrase alone |
| PRV-P40 | after a failed commit the old record is verified current, or the outcome is `Unknown` and `InDoubt`, never `RolledBack` | failure reported as rolled back without reading back |
| PRV-P41 | nothing is committed unless association and the required checks pass at the time of `Commit` | `Commit` writes without re-checking |
| PRV-P42 | a clock that does not advance across 1,000 paced polls closes the window and rolls back a trial | the stall counter never fires or is reset by traffic; counts datagram-driven calls |
| PRV-P43 | the third unrefunded charge of a budget closes the window to it, txn or not, and no window outlasts 30 minutes after its delay | a txn extension grants new attempts or never ends |
| PRV-P44 | after a `recovered: true` open, the +1 is committed before the adapter reports the store open, and `failed` never wraps | the +1 deferred to the next handshake; 255 plus 1 becomes 0 |
| PRV-P45 | failures on the radio transports never delay or close the serial budget, nor the reverse; neither budget exceeds its limit, except the +1 of a recovered open, which applies to both | one shared counter |
| PRV-P46 | an unassigned type, number or reserved bit is refused, never read as some other value | an unknown phase read as `Unknown`; reserved bits ignored |

Exhaustive checks: the machine tables over all (state, event) pairs; the
check-symbol property over all single and double errors; power cuts over every
store step. Fuzz: datagrams, messages, each body, the QR and code parsers.

## 16. Bricks, capabilities and sections

| Issue | Brick | Sections | `required_capabilities` |
|---|---|---|---|
| [#23383](https://github.com/adhithyan15/coding-adventures/issues/23383) | `provision-codec` | 5.1, 5.3 to 5.5, 12, 20; PRV-P1 to P4, P39, P46 | `[]` |
| [#23384](https://github.com/adhithyan15/coding-adventures/issues/23384) | `p256-group` | 6.2 (point and scalar rules), constant time | `[]` |
| [#23385](https://github.com/adhithyan15/coding-adventures/issues/23385) | `spake2plus` | 6.1, 6.2; P7, P7b, P8 | `[]` (randomness is injected) |
| [#23386](https://github.com/adhithyan15/coding-adventures/issues/23386) | `provision-session` | 5.2, 6, 7; P5, P6, P9 to P19, P35, P45 | `[]` |
| [#23387](https://github.com/adhithyan15/coding-adventures/issues/23387) | `provision-machine` | 8, 12; P20 to P24, P29, P30, P37, P41 to P43 | `[]` |
| [#23388](https://github.com/adhithyan15/coding-adventures/issues/23388) | `credential-store` | 10 and RAD02 6.4; P25 to P27, P36, P38, P40, P44 | core `[]`; a flash or file adapter: read and write of exactly its region |
| [#23389](https://github.com/adhithyan15/coding-adventures/issues/23389) | `network-join` | 9; P28; PF-N, PF-I | port and fake `[]`; a real adapter: the one radio or network service it is given |
| [#23390](https://github.com/adhithyan15/coding-adventures/issues/23390) | `provision-serial` | 4 (serial); PF-T9 | framing `[]`; adapter: the one serial port |
| [#23391](https://github.com/adhithyan15/coding-adventures/issues/23391) | `provision-ble` | 4 (BLE); PF-T8, T11 | mapping `[]`; adapter: the one controller (the taxonomy gap of RAD00 section 9 applies) |
| [#23392](https://github.com/adhithyan15/coding-adventures/issues/23392) | `provision-softap` | 4 (SoftAP); PF-T10, N6 | mapping `[]`; adapter: `net:listen` on the one address and port, and the radio |
| [#23393](https://github.com/adhithyan15/coding-adventures/issues/23393) | `setup-payload` | 11; P32, P33 | `[]` |
| [#23394](https://github.com/adhithyan15/coding-adventures/issues/23394) | `provision-sim` | 14, 15 (P34), all layers together | `[]`, test builds only |

**Primitives that already exist** under `code/packages/rust/`:
`chacha20-poly1305`, `hkdf`, `hmac`, `pbkdf2`, `sha256`, `zeroize`, `ct-compare`
and `tls-p256-field`. None of them declares `#![no_std]` today, and
`tls-p256-field` disclaims constant-time execution. A `no_std` build and a
constant-time check of what each brick uses are preconditions of #23384, #23385
and #23386. **COBS** and **CRC-32** have no brick yet; #23390 needs both.

Composition roots add `rand:read` for the entropy adapter and `time:read` and
`time:sleep` for the clock adapter. Fakes declare `[]`.

Every transport passes one shared `PacketLink` conformance suite, run against its
fake and its adapter; zero cases run is a failure.

**Order:** #23383, #23384, #23385, #23386, #23387 with #23388 and #23389, then
#23390, #23393, #23394, then #23391 and #23392. Nothing up to the serial
transport needs hardware or a radio stack.

## 17. What this does not claim

- Nothing is implemented, verified or run on hardware.
- SPAKE2+ on P-256 is not post-quantum. RFC 9383 is Informational.
- Constant-time behaviour must be measured per brick and reviewed; a test suite
  does not show it.
- Fakes and the simulated air are models. Real radios, phones' access-point
  behaviour and flash power-loss behaviour need their own recorded evidence.

## 18. Divergences and open questions

**Divergences from the research proposal behind #23380**

- No `Ack` and no unsolicited `Status`: the protocol is request and response, and
  progress is polled.
- A candidate is held in memory only. A reboot during a trial needs no stored
  trial state.
- The short code exists only as a per-arming code shown by the device.
- One record suite (ChaCha20-Poly1305).

**Relation to DIO12.** An earlier draft, DIO12 (edge onboarding), describes
onboarding for one application with a different key exchange and its own
messages. This spec is the general one. Whether DIO12 adopts it is open; nothing
here changes DIO12.

| Question | Default until decided |
|---|---|
| enterprise (802.1X) networks and static addressing | not in v1; refused with `SecurityModeUnsupported` |
| more than one stored network | one |
| GATT service and characteristic identifiers | fixed in #23391 |
| may a provisioned device accept new credentials without a button | no |

## 19. Open decisions for the owner

Each row is what the spec does today, the conservative default until the owner
decides otherwise.

| # | Decision | Default taken | Trade-off |
|---|---|---|---|
| 1 | denial-of-service posture | the session is taken only at a charged `ShareP`; a third `Hello` replaces the link that has waited longest; bad records never end a session | a session cannot be taken or ended cheaply, but a continuous `Hello` flood, or holding the transport's connection slots, still delays the owner |
| 2 | lockout | delay of at most 3600 s before the window; only a verified code or a physical factory reset clears `failed` | once the attacker stops, the owner waits at most an hour; while an attacker keeps spending attempts in every window, the owner is kept out (residual, §7) |
| 3 | a static code never rotates | static; no rotation in v1. A device with a display should use class 2 | a photograph of the label works for the device's life |
| 4 | arming at power-on with no credentials | the button | power-on arming is the convenience option: easier first set-up, but whoever can cut power can open a window, and still needs the code |
| 5 | PBKDF2 or a memory-hard function; iteration floor | PBKDF2-HMAC-SHA-256, floor 1,000 iterations; revisit | the secret is random, so stretching matters little; a memory-hard function costs RAM small devices lack |
| 6 | our own P-256 arithmetic at a security boundary | no hardware use until constant-time evidence exists: for each secret-dependent operation on each target, a timing test over at least 1,000,000 measurements with Welch \|t\| below 4.5, and review of the generated code for secret-dependent branches and indexes | delays hardware use; an established library would bring unreviewed code and its own authority |
| 7 | temporary access point | open network, plain HTTP; all security in the record layer | anyone can join and see record sizes and timing; a passphrase adds a second thing to print and type |
| 8 | how a blank store becomes usable | both a factory format step and a first-use physical reset are supported (RAD02 6.4.6); neither bricks | a factory step needs tooling; first-use reset needs the person to press it before the device can be provisioned |
| 9 | superseded configuration records | erased once the new one verifies (`keep_fallback` false, RAD02 6.4.7); the attempts store keeps a fallback | with a configuration fallback a failed current slot would not need a reset, but an old passphrase would stay at rest and could return |
| 10 | maximum window lifetime | 30 minutes after the delay | longer helps a slow trial; shorter limits how long txns can hold a window open |
| 11 | serial attempt budget | separate from the radio transports, so the owner can get past a radio attacker | someone with physical access to serial gets 3 more guesses per window, on top of the radio's |
| 12 | may a build ever expose serial over a radio bridge | no | yes would give set-up without a cable, but the bridged port must use the radio budget, and a wrong tag would hand a radio attacker the serial budget |
| 13 | extending the registry | unassigned values and reserved bits are refused; a new one ships only with a new protocol version | an older installer never guesses, but cannot read a newer device's session without the older version |
| 14 | security of a scanned network | the strongest of open, WPA2, WPA3 offered; anything else is `Other`, which cannot be chosen | a mixed network is shown as WPA3, though joining with WPA2 as the minimum also works |
| 15 | what `Info` reports | five capability bits and five network states (20.4) | more detail would tell anyone holding the code more about the device |
| 16 | optional `Status` fields | none: all seven are present, with 0 for none | a few bytes, for one encoding and no guessing about absence |
| 17 | order of version and suite lists | strictly ascending, so no repeats | a sender cannot express a preference; the highest common value wins anyway |
| 18 | reason when nothing failed in a join | `Cancelled` after `Abort`; `Timeout(Commit)` when the fail-safe expires, a stage added for it | two more values, rather than reusing a join error that did not happen |
| 19 | retry-after range | 1 to 3600 seconds, only with `RateLimited` | a remaining delay under one second is sent as 1 |
| 20 | what `retry-after` discloses | the exact seconds left | a coarse bucket would say less about the failed count, but the person waits longer than needed or retries early |

## 20. Wire registry

Every number PRV00 puts on the wire. Rules for all of them:

- A value keeps its meaning for ever. A retired value is never assigned again.
- Anything not listed is **reserved**. A decoder refuses a reserved type, value
  or bit with `Malformed`; it never maps one to another value or to a default,
  and never ignores a reserved bit.
- A new value is assigned only together with a new protocol version (6.1), and
  is sent only in a session of that version or later.
- Two exceptions keep negotiation and extension working: a version or suite
  number the receiver does not know is carried in a list and not chosen; and an
  unknown optional **tag** (0x80 to 0xFF) is skipped (5.3).

### 20.1 Message types

| Type | Message | Answers |
|---|---|---|
| 0x01 to 0x05, 0x0F | handshake (5.4) | |
| 0x10 | sealed envelope | |
| 0x20 to 0x29 | requests (5.5) | |
| 0x30 | `Ok` (no fields) | `Identify`, `Scan`, `SetCredentials`, `Close` |
| 0x31 | `Info` | `ConfirmP`, `GetInfo` |
| 0x32 | `ScanPage` | `GetScan` |
| 0x33 | `Status` | `Apply`, `GetStatus`, `Commit`, `Abort` |
| 0x3F | `Error` | any request |

Reserved: 0x00, 0x06 to 0x0E, 0x11 to 0x1F, 0x2A to 0x2F, 0x34 to 0x3E and 0x40
to 0xFF.

### 20.2 Handshake fields

- **Version and suite lists**: 2 to 16 bytes, an even number, so one to eight
  values, **strictly ascending** (no repeats). The value 0 is reserved.
- **Code class**: 1 static, 2 per arming.
- **Transport** (`TransportId`, 3.1): 1 serial, 2 BLE GATT, 3 SoftAP HTTP.
- **`Refuse`**: field 1 is one of an allow-list: `UnsupportedVersion`,
  `UnsupportedSuite`, `Malformed`, `TooLarge`, `NotArmed`, `Busy`,
  `RateLimited`, `AuthFailed`, `StorageFailed`, `StorageCorrupt`,
  `EntropyFailed`, `ClockFault`, `Internal`; any other code in a `Refuse` is
  `Malformed`. Field 2 is present **if and only if** the code is `RateLimited`,
  and is 1 to 3600. A `Refuse` that breaks this is `Malformed`; like any
  `Refuse` it changes nothing an installer offers or accepts.
- **`Error`** carries every code of 20.3 that may be sent except `AuthFailed`,
  `NotArmed` and `RateLimited`.

### 20.3 Errors (u16)

0x0000 means "no error" and appears only in `Status`.

| Range | Values |
|---|---|
| 0x01xx protocol | 0101 `UnsupportedVersion`, 0102 `UnsupportedSuite`, 0103 `Malformed`, 0104 `TooLarge`, 0105 `NotArmed`, 0106 `Busy`, 0107 `RateLimited`, 0108 `AuthFailed`, 0109 `ReplayDetected`, 010A `SessionExpired`, 010B `Conflict`, 010C `NotReady`, 010D `AlreadyCommitted`, 010E `NotCurrent` |
| 0x02xx network | 0201 `NetworkNotFound`, 0202 `WrongCredentials`, 0203 `SecurityModeUnsupported`, 0204 `ApRejected`, 0205 `ApCapacity`, 0206 `WeakSignal`, 0207 `AddressTimeout`, 0208 `AddressRefused`, 0209 `AddressConflict`, 020A `NoGateway`, 020B `DnsFailed`, 020C `Unreachable`, 020D `LinkLost` |
| 0x03xx platform | 0301 `StorageFailed`, 0302 `StorageCorrupt`, 0303 `StorageFull`, 0304 `RadioFault`, 0305 `EntropyFailed`, 0306 `ClockFault`, 0307 `Internal` |
| 0x04xx flow | 0401 `Cancelled`; 0410 + stage for `Timeout(stage)`: 0411 to 0416 the join stages, 0418 `Commit` |

`Timeout(Response)` is 0417. It is the installer's own result and is never sent:
on the wire it is `Malformed`. Everything else, including all of 0x05xx to
0xFFFF, is reserved.

**Stages**: 1 `Associate`, 2 `KeyHandshake`, 3 `Address`, 4 `Gateway`, 5 `Dns`,
6 `Reachability`, 7 `Response`, 8 `Commit` (the commit fail-safe). A failed join
stage is reported with the network error that names its cause when one exists,
and with `Timeout(stage)` otherwise.

### 20.4 `Info`

**Capability bits** (u32): bit 0 joins WPA2, bit 1 joins WPA3, bit 2 joins hidden
networks, bit 3 can scan, bit 4 can identify itself. Bits 5 to 31 are reserved.

**Network state**: 1 no committed credentials, 2 committed and connected, 3
committed and not connected, 4 a trial in progress, 5 storage fault. A storage
fault is reported before the others, then a trial.

### 20.5 Scanning

`ScanPage` state: 1 running, 2 done, 3 failed. Page count is 0 to 4 (64 entries
kept, 16 to a page) and pages count from 0. Unless the state is done, the page
count is 0 and there are no entries. A page at or beyond the count has no
entries. `GetScan` before any scan is answered `Error(NotReady)`.

Field 3 is always present. Its value is 0 to 16 entries, one after another:

```text
entry = length (u16, big-endian) | group
group = 1: SSID, 0 to 32 bytes; 2: security, 1; 3: signal, 1 (i8, dBm)
```

All three fields are required, under the rules of 5.3; the group is the second
and last level of nesting. Entries keep the device's order, and two may be
equal. Bytes left over, or a length past the end, are `Malformed`.

Entry security: 0 open, 1 WPA2-Personal, 2 WPA3-Personal, 3 `Other`. A network
offering several of the first three is reported as the strongest. `Other` is for
display only: `SetCredentials` accepts 0, 1 and 2, and 3 there is `Malformed`.

### 20.6 `SetCredentials`

**Required checks** (one byte): bit 0 `Gateway`, bit 1 `Dns`, bit 2
`Reachability`. Bits 3 to 7 are reserved.

A broken security or passphrase rule of 5.5 (a passphrase with `Open`, a wrong
length, a byte that is not printable, 64 bytes that are not hexadecimal or are
given for WPA3) is `Malformed`. `TooLarge` is only for a message over 2,048
bytes. `SecurityModeUnsupported` is a result of joining, never of decoding.

### 20.7 `Status`

All seven fields are required; none is optional.

| Field | Values |
|---|---|
| phase | 1 `Unknown`, 2 `Staged`, 3 `Trying`, 4 `AwaitingCommit`, 5 `Committed`, 6 `RolledBack` |
| stage | 0 none, or 1 to 6 |
| error | 0, or an error of 20.3 that may be sent |
| warnings | bit 0 `NoInternet`, bit 1 `CaptivePortalSuspected`, bit 2 `WeakSignal`, bit 3 `RestoreFailed`; bits 4 to 15 reserved |
| detail confidence | 0 none, 1 `Reported`, 2 `Inferred` |
| seconds until rollback | 0 to 120 |

The fields must agree, or the message is `Malformed`:

| phase | error | stage | seconds |
|---|---|---|---|
| `Unknown` | 0 or `StorageCorrupt` | 0 | 0 |
| `Staged` | 0 | 0 | 0 |
| `Trying` (also while rolling back) | 0 | 0 to 6 | 0 |
| `AwaitingCommit` | 0 | 0 | 0 to 120 |
| `Committed` | 0 | 0 | 0 |
| `RolledBack` | not 0 | 0 to 6 | 0 |

Detail confidence is 0 exactly when the error is 0.
`Reported` is used for an error the device raised itself. A rollback after
`Abort` carries `Cancelled`; after the commit fail-safe expires,
`Timeout(Commit)`.

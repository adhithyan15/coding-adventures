# RAD00: our own radio stacks behind the link interface

| Field | Value |
|---|---|
| Subject | Bluetooth LE and Classic, Wi-Fi station, and the IEEE 802.15.4 family (Thread, Zigbee), written by us, behind the same interfaces as the operating-system adapters |
| Issue | [#23359](https://github.com/adhithyan15/coding-adventures/issues/23359). Tracking: [#23358](https://github.com/adhithyan15/coding-adventures/issues/23358), [#23381](https://github.com/adhithyan15/coding-adventures/issues/23381), [#23406](https://github.com/adhithyan15/coding-adventures/issues/23406) |
| Builds on | [BT00](BT00-bluetooth-overview.md) to [BT03](BT03-bluetooth-debugging.md), [DIO00](DIO00-fault-plan-and-device-link.md), [DIO01](DIO01-mono-clock.md), [DIO02](DIO02-packet-link-adapters.md), [DIO04](DIO04-ble-link.md), [D24](D24-ieee802154.md), [D25](D25-zigbee-stack.md), [D27](D27-thread-stack.md), [VER00](VER00-verified-shipping-program.md) |
| Companion | [RAD01](RAD01-simulated-air.md), the simulated air every stack is tested on |
| Status | **Specification only.** No crate that this document newly names exists. Some 802.15.4, 6LoWPAN, Thread and Zigbee codecs do exist (see "What the repository already has") |

## 1. What and why

An operating system gives a program Bluetooth and Wi-Fi for free. A
microcontroller running with no operating system gives it a radio, a few
registers or a vendor driver, and nothing else. This spec describes the code
between those two points, written by us, so that a device can talk over the air
on bare metal.

The promise to everything above is narrow:

> An application holds a `PacketLink`, a `ByteLink` or a `Connector`
> ([DIO00](DIO00-fault-plan-and-device-link.md)). It cannot tell whether an
> operating system or our own stack is underneath.

That is why the top of each of our stacks is not a new interface. It is the
interface the operating-system adapters already implement or are specified to
implement. Choosing "our stack" is a choice made where the program is put
together (its composition root), not inside any reusable crate.

### Words used here

| Word | Meaning |
|---|---|
| Port | a small trait that a layer receives from outside. Everything below a port can be replaced by a fake |
| Controller | the part that runs the timing-critical radio protocol (often a separate chip or a vendor library) |
| Host | the protocol software that talks to a controller |
| Vendor blob | a binary we can link or load but not read or change |
| Fail closed | when in doubt, refuse, stop or drop, and say so with a typed error. Never continue on a guess |
| Sans-I/O | a protocol written as a state machine that does no input or output itself: it is handed packets, commands and the time, and hands back packets, events and the next time it wants to be woken |

## 2. Scope

| Family | In scope for v1 | Role we play |
|---|---|---|
| Bluetooth LE | HCI host: GAP, L2CAP, ATT, GATT, pairing (LE Secure Connections) | central and peripheral |
| Bluetooth Classic | HCI host: L2CAP, SDP, RFCOMM, serial-port profile | initiator first |
| Wi-Fi | 802.11 frame codec, WPA2-Personal then WPA3-SAE supplicant, station MLME | station only |
| IEEE 802.15.4 | MAC, 6LoWPAN, Thread, Zigbee | full mesh node roles, climbed in steps |

Long-range links ([#23420](https://github.com/adhithyan15/coding-adventures/issues/23420)),
software-defined radio
([#23405](https://github.com/adhithyan15/coding-adventures/issues/23405)) and our
own Bluetooth LE link layer
([#23404](https://github.com/adhithyan15/coding-adventures/issues/23404)) are
later steps that reuse the same rules.

## 3. Layers and ports

```text
  application, dialects, provisioning
     |   ByteLink / PacketLink / Connector (DIO00)        <- the seam an app sees
  link adapters
     device-link-ble, device-link-rfcomm      TCP and UDP links     mesh links
     |                                        |                     |
     |  bt-core traits (BT01)                 |  NetDevice,         |  MeshDatagram
     |                                        |  WifiStation        |
  +--+--------------+   +---------------------+-+   +---------------+----------+
  | our BT host     |   | our IP stack (#22797) |   | Thread      | Zigbee     |
  |  GATT/ATT  SDP  |   +-----------+-----------+   |  MLE, mesh  |  APS, ZCL  |
  |  SMP     RFCOMM |   | our supplicant, MLME  |   |  6LoWPAN    |  NWK       |
  |  L2CAP          |   | our 802.11 codec      |   +-------------+------------+
  |  HCI codec      |   +-----+-----------+-----+   | our 802.15.4 MAC         |
  +--------+--------+         |           |         +-------------+------------+
           | HciPort          | Wifi80211Port  WifiFullMacPort    | Ieee802154RadioPort
  +--------+--------+         |           |                       |
  | controller:     |   +-----+-----------+------+   +------------+------------+
  | vendor, or our  |   | chip MAC/PHY (vendor)  |   | registers or vendor     |
  | link layer      |   +------------------------+   | radio driver            |
  |  | RadioPhyPort |                                                          |
  +--+--------------+----------------------------------------------------------+
                 real radio, or the simulated air (RAD01)
```

Operating-system backends (BlueZ, CoreBluetooth, OS sockets) sit beside our
stacks at the same seam. They are not replaced; they are the other choice.

### 3.1 Rules every layer follows

1. **Sans-I/O core.** Each protocol layer is a state machine:
   `handle(input, now) -> outputs` plus `next_deadline() -> Option<Ticks>`.
   It owns no thread, socket, timer or random source. Blocking traits such as
   `bt-core`'s are thin wrappers that drive the core with an injected pump. This
   is what lets a whole network of devices run single-threaded and replayably in
   the simulated air.
2. **Ports are pulled, not called back**, take a `mono_clock::Wait` where they
   can block, and never wait without a bound. The sans-I/O cores only ever use
   `NoWait`.
3. **A port carries no vendor type** and no assumption about one chip. A port
   reports what its hardware does itself (acknowledgements, CSMA, encryption,
   frame check sequence) as a capability record, and the layer above reads it.
   Doing a step twice, or neither side doing it, is a bug the conformance suite
   must catch.
4. **A layer takes only the port beneath it**, plus the shared services of
   section 3.3. It never reaches around a layer.
5. `#![forbid(unsafe_code)]` and `no_std + alloc` for every protocol crate.
   `unsafe` lives only in chip or operating-system adapter crates
   ([#22954](https://github.com/adhithyan15/coding-adventures/issues/22954)).

### 3.2 The ports

Signatures are sketches; the port specs
([#23395](https://github.com/adhithyan15/coding-adventures/issues/23395) and the
implementation units) settle names and error variants.

```rust
/// Bluetooth: between host and controller.
pub trait HciPort {
    fn send(&mut self, kind: HciKind, packet: &[u8], wait: Wait) -> Result<(), PortError>;
    fn recv(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<(HciKind, usize)>, PortError>;
    fn limits(&self) -> HciLimits;          // largest packet of each kind
}
pub enum HciKind { Command, AclData, ScoData, Event, IsoData }

/// Wi-Fi chip that keeps the MAC, and normally the key handshake, to itself.
pub trait WifiFullMacPort {
    fn scan(&mut self, filter: &ScanFilter, wait: Wait) -> Result<(), PortError>;
    fn join(&mut self, network: &NetworkId, secret: &Secret, policy: SecurityPolicy,
            wait: Wait) -> Result<(), PortError>;
    fn leave(&mut self, wait: Wait) -> Result<(), PortError>;
    fn send(&mut self, ethernet_frame: &[u8], wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<WifiEvent>, PortError>;    // Scan, Link(up|down reason), Frame
}

/// Wi-Fi chip that hands us 802.11 frames: our MLME and supplicant run above it.
pub trait Wifi80211Port {
    fn set_channel(&mut self, channel: WifiChannel, wait: Wait) -> Result<(), PortError>;
    fn transmit(&mut self, frame: &[u8], wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<RadioEvent>, PortError>;   // Received, TxDone
    fn install_key(&mut self, slot: KeySlot, key: &Secret, rsc: u64, wait: Wait)
        -> Result<(), PortError>;   // rsc: receive sequence counter the peer is already at
    fn capabilities(&self) -> WifiRadioCaps;        // CCMP in hardware, ACK, retries, FCS
}

/// IEEE 802.15.4 radio: MAC frames in and out.
pub trait Ieee802154RadioPort {
    fn set_channel(&mut self, channel: u8, wait: Wait) -> Result<(), PortError>;
    fn set_filter(&mut self, filter: AddressFilter) -> Result<(), PortError>;
    fn transmit(&mut self, frame: &[u8], options: TxOptions, wait: Wait) -> Result<(), PortError>;
    fn energy_scan(&mut self, duration: Duration, wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<RadioEvent>, PortError>;   // Received {rssi, lqi, at}, TxDone
    fn capabilities(&self) -> RadioCaps;            // auto ACK, auto CSMA-CA, FCS, timestamps
}

/// The lowest port: used only by link layers we write ourselves.
pub trait RadioPhyPort {
    fn schedule(&mut self, op: PhyOp<'_>) -> Result<(), PortError>; // Tx or Rx window at a device time
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<PhyEvent>, PortError>;
    fn now(&self) -> RadioTime;                                     // the radio's own counter
}
```

A Wi-Fi join reports the security it actually negotiated. `WifiStation` (join,
leave, scan, status) and `NetDevice` (Ethernet-style frames) are the two upward
faces of our Wi-Fi stack and of a full-MAC chip alike.

### 3.3 Shared services, all injected

| Service | Port | Notes |
|---|---|---|
| time | `MonoClock`, `Pacer` ([DIO01](DIO01-mono-clock.md)) | never wall-clock time |
| randomness | `Entropy` | fills a buffer or fails (section 7.2); a failure stops key generation and pairing |
| secrets | `KeyStore` | keys and passphrases; values are zeroized when dropped; never in errors or traces |
| durable counters and bonds | `RadioStore` | built on [DQ00](DQ00-record-log.md); atomic; power-cut tested |
| simulated radio | [RAD01](RAD01-simulated-air.md) | behind the radio ports, test builds only |

### 3.4 Where each stack meets the link interface

| Our stack provides | Trait it implements | What the app sees |
|---|---|---|
| Bluetooth LE host | `BleCentral`, `GattServer`, `Adapter`, `Bonds` ([BT01](BT01-bluetooth-interfaces-and-links.md)) | `device-link-ble` gives a `PacketLink`, unchanged |
| Bluetooth Classic host | `ClassicConnector` | a `ByteLink`, `Delivery::Buffered` |
| Wi-Fi station | `NetDevice` and `WifiStation` under our IP stack | TCP `ByteLink` ([DIO03](DIO03-tcp-link.md) rules), UDP `PacketLink` ([DIO02](DIO02-packet-link-adapters.md)), a `Bearer` ([DIO07](DIO07-edge-uplinks.md)) |
| Thread | 802.15.4 MAC, 6LoWPAN, IPv6 | UDP `PacketLink`, `Delivery::Unacked`, payload limit reported |
| Zigbee | APS | a `PacketLink` bound to one (address, endpoint, cluster); `Acked` only when APS acknowledgement is on |

The acknowledgement words keep their DIO00 meaning. A mesh hop acknowledgement
is not an end-to-end one, so a link never reports more than it can prove.

## 4. What the repository already has

Checked on `origin/main`, 2026-12-26.

| Crate | Holds | Not yet |
|---|---|---|
| `ieee802154-core` | MAC frame parse and encode, beacon payloads, security header | brick-level evidence; MAC state machines |
| `ieee802154-security` | CCM* nonce, CCM* encrypt and decrypt, key store, outgoing counter store, replay window | see section 14, divergence 3 |
| `sixlowpan` | dispatch, IPHC parsing, UDP NHC, fragments and reassembly | full decompression |
| `thread-mle` | MLE messages, TLVs, attach state primitives | security, mesh routing |
| `zigbee-nwk`, `zigbee-aps`, `zigbee-zdo`, `zigbee-zcl` | frame codecs, tables, mappings | security, joining, routing |
| `board-vm-bluetooth` | host-side endpoint parsing, a macOS central | not an HCI host |

We extend and harden these crates. We do not write second copies. Each reaches
the evidence bar of section 11 before anything relies on it.

## 5. What is ours on each chip

From research done 2026-12-26 against vendor documentation and open-source
drivers. Anything marked *unconfirmed* must be confirmed by a spike before code
relies on it.

| Target | Wi-Fi radio and MAC | Wi-Fi supplicant | Bluetooth below HCI | Bluetooth host | 802.15.4 | IP and above |
|---|---|---|---|---|---|---|
| ESP32 (original) | vendor libraries | ours only if the driver allows replacing it (*unconfirmed*, [#23402](https://github.com/adhithyan15/coding-adventures/issues/23402)) | vendor libraries, LE and Classic | ours, over virtual HCI | none | ours |
| ESP32-C6, H2 | vendor libraries (H2 has no Wi-Fi) | as above | vendor libraries, LE only | ours | vendor radio driver below our port; MAC and above ours | ours |
| CYW43439 (Pico W class) | chip firmware | chip firmware, **not ours** | chip firmware | ours, LE and Classic | none | ours |
| nRF52840 | none | none | **ours from the radio registers** ([#23404](https://github.com/adhithyan15/coding-adventures/issues/23404)), or a third-party controller image over HCI first | ours, LE only | **ours from the radio registers** ([#23416](https://github.com/adhithyan15/coding-adventures/issues/23416)) | ours |
| Computer with a plug-in Bluetooth controller | operating system | operating system | controller firmware | ours, if the OS does not claim the controller | none | operating system |

Three statements follow, and documentation must not say more than these:

- **No candidate chip lets us own the Wi-Fi physical layer.** Experimental
  open-MAC work exists for the two oldest ESP32 parts and still uses vendor code
  to initialise the radio. It is not part of v1.
- **The nRF52840 is the one target here** where Bluetooth LE and 802.15.4 can be
  ours from registers upward with no binary blob.
- A **linked** vendor blob runs with access to all of the device's memory, so it
  is trusted with our keys and our memory safety whether we like it or not. What
  it hands us is still bounded and parsed like radio bytes. A call that never
  returns cannot be timed out from inside; a hardware watchdog resets the device
  (fault X7).
- **By default no vendor library is linked.**
  [BT02](BT02-bluetooth-backends.md) forbids linking C libraries, so the ESP32
  adapters above are not built until the owner confirms an exception (rule
  RAD-F22). Firmware that a separate chip loads and runs itself (CYW43439) is
  not linked into our program.

## 6. Cryptography

We never invent primitives, and never re-implement one inside a protocol crate.

### 6.1 What each protocol needs

| Protocol function | Primitives |
|---|---|
| 802.15.4, Thread and Zigbee frame security | AES-128 in CCM* |
| Zigbee key derivation and install codes | AES-MMO hash, HMAC over it |
| Thread key derivation | HMAC-SHA-256 |
| Thread commissioning | PSKc by PBKDF2 with AES-CMAC-PRF-128; EC-JPAKE on P-256; DTLS with AES-CCM-8 |
| LE pairing (Secure Connections) | P-256 ECDH, AES-CMAC, entropy |
| LE privacy addresses | AES-128 block |
| LE link encryption (only in our own link layer) | AES-CCM |
| Classic pairing and encryption | done by the controller; the host stores link keys |
| WPA2-Personal | PBKDF2-HMAC-SHA-1, HMAC-SHA-1, AES key wrap, AES-CCM (CCMP); with protected management frames also SHA-256 and AES-CMAC |
| WPA3-SAE | P-256 group operations, hash-to-element, HMAC-SHA-256 and its key derivation; the 4-way handshake then uses an **AES-CMAC** EAPOL MIC (not the WPA2 HMAC-SHA-1 one), AES key wrap and AES-CCM; protected management frames are mandatory |

### 6.2 What exists and what is missing

| Primitive | In the repository | Note |
|---|---|---|
| AES block | `aes` | `aes128_encrypt_block_fixed` is the fixed-work form; the other entry points use secret-indexed tables and are not used on secrets |
| SHA-256, SHA-1, HMAC, HKDF, PBKDF2 | `sha256`, `sha1`, `hmac`, `hkdf`, `pbkdf2` | reused |
| constant-time compare, zeroize, OS random | `ct-compare`, `zeroize`, `csprng` | bare metal needs an `Entropy` adapter for the chip's generator |
| X25519, ChaCha20-Poly1305 | `x25519`, `chacha20-poly1305` | not needed by these radio protocols |
| P-256 field | `tls-p256-field` | field only, no group |
| AES-CCM (general) | **missing** | a private CCM* lives inside `ieee802154-security` |
| AES-CMAC, AES key wrap, AES-MMO | **missing** | no crate found by name search |
| P-256 group, ECDH, SAE, EC-JPAKE | **missing** | |

The same search found no CRC crate. Each frame check sequence (16, 24 or 32
bits) is part of its codec and is tested against published frames.

### 6.3 Order of new primitive bricks

Each is its own crate with published test vectors, a constant-time statement
that says what was and was not measured, and mutants. Protocol code takes them
as dependencies.

| Order | Brick | Vectors | First user | Issue |
|---|---|---|---|---|
| C1 | `aes-ccm` (CCM with any tag length including 8, and CCM*), on the fixed-work block | RFC 3610; IEEE 802.15.4 annex examples | 802.15.4 MAC ([#23409](https://github.com/adhithyan15/coding-adventures/issues/23409)) | [#23427](https://github.com/adhithyan15/coding-adventures/issues/23427) |
| C2 | `aes-cmac`, with AES-CMAC-PRF-128; its use in PBKDF2 is not yet done, tracked in [#23712](https://github.com/adhithyan15/coding-adventures/issues/23712) | RFC 4493, RFC 4615 | LE pairing, protected management frames, Thread PSKc | [#23428](https://github.com/adhithyan15/coding-adventures/issues/23428) |
| C3 | P-256 group and ECDH | RFC 5903; Bluetooth Core sample data | LE pairing | [#23384](https://github.com/adhithyan15/coding-adventures/issues/23384) |
| C4 | `aes-mmo` | Zigbee specification annex | Zigbee security | [#23429](https://github.com/adhithyan15/coding-adventures/issues/23429) |
| C5 | `aes-keywrap` | RFC 3394 | WPA2 group key | [#23430](https://github.com/adhithyan15/coding-adventures/issues/23430) |
| C6 | SAE and EC-JPAKE on C3 | the protocol specifications' vectors | WPA3, Thread commissioning | [#23431](https://github.com/adhithyan15/coding-adventures/issues/23431) |

`aes-ccm` needs only encryption of one block, which the fixed-work entry point
already offers for AES-128. Key unwrap needs the inverse cipher in fixed-work
form, which does not exist yet and is part of C5.

### 6.4 `aes-ccm` (C1): contract

One crate, `no_std`, no allocation, no capabilities, on the fixed-work AES-128
block. It holds CCM (RFC 3610; NIST SP 800-38C) and CCM\* (IEEE 802.15.4 annex
B), which is CCM with two additions: a tag length of 0, and the security levels
that say which bytes are only authenticated and which are also encrypted.

| Operation | Input | Rules |
|---|---|---|
| `seal::<M>` / `open::<M>` (CCM) | nonce of 7 to 13 bytes, associated data, payload in place, tag of `M` bytes | `M` is 4, 6, 8, 10, 12, 14 or 16 and is fixed by the type, never by received data |
| `seal_level` / `open_level` (CCM\*) | level 1 to 7, 13-byte nonce, header, payload in place, MIC buffer | levels 1 to 3 (MIC only) authenticate header then payload and leave both clear; levels 5 to 7 authenticate the header, and encrypt and authenticate the payload; level 4 encrypts only |
| `decrypt_unauthenticated` (level 4), behind the non-default cargo feature `unauthenticated-decrypt` | level, 13-byte nonce, payload in place | the only operation named for decrypting without a tag; any level but 4 is a typed error and writes nothing; `open_level` refuses level 4 |

- Level 0 (no security) is not an operation of the crate.
- The feature is a guard against accidental use, not a barrier: counter mode is
  its own inverse, so `seal_level` at level 4 applied to a ciphertext also
  yields the plaintext.
- **A caller that uses one key at more than one level puts the level in the
  nonce**, as the IEEE 802.15.4 nonce does (source address, frame counter,
  security level). CCM\* itself does not bind the level: with one nonce, a
  level 2 frame with header `H` and payload `P` also opens at level 6 with
  header `H||P` and an empty payload, because `B0`, the associated data and
  `S0` are the same bytes (likewise 1 with 5, and 3 with 7). Nothing is forged,
  but the meaning of the bytes changes.
- With a nonce of `n` bytes the payload is at most `2^(8(15-n)) - 1` bytes. A
  wrong nonce length, a longer payload or a wrong MIC length is a typed error,
  checked before anything is written.
- `open` and `open_level` check the tag in constant time **before** writing any
  plaintext: a refused call leaves the caller's buffer as it was.
- The caller must never use one nonce twice under a key, limits the number of
  uses of a key (SP 800-38C appendix B: at most 2^61 block cipher calls), and
  handles replay. The crate keeps no state between calls and cannot check
  these.
- The key is wiped on drop and never appears in `Debug` output.

## 7. Security invariants and fail-closed rules

Where a chip performs a step, the rules for that step are the vendor's. The
adapter lists them as `not-ours` in its assurance report, never as passed. Only
RAD-I1 to RAD-I3, RAD-I10 to RAD-I12, RAD-F4, RAD-F10, RAD-F20 and RAD-F21 may
be `not-ours`; all others stay ours. The conformance cases of a `not-ours` rule count as `not-run`.
Test: an adapter report that marks any other id `not-ours` is rejected; mutant:
any id is accepted.
RAD-F12 and RAD-F19 are checked against what the chip reports, and `Unknown`
fails. Test: a full-MAC fake reporting `Unknown` is refused; mutant: the adapter
assumes the requested level. Section 7.3 names, for each rule, the test that
checks it and the mutant that test must fail.

### 7.1 Invariants and rules

**Invariants**

- **RAD-I1** One (key, nonce) pair never protects two different byte strings.
  Outgoing frame and packet counters are reserved in durable storage in blocks
  *before* use, so a reset skips values and never repeats them. A key whose
  counter state is unknown is not used to send: it never starts again at zero.
- **RAD-I2** An incoming replay counter advances only *after* the frame's
  integrity check passed.
- **RAD-I3** A key is installed at most once; a repeated handshake message
  never resets a nonce or replay counter.
- **RAD-I4** A key is bound to the peer identity and security level it was
  negotiated with. A lower level never reuses it.
- **RAD-I5** A negotiated security level is data the link reports
  (`LinkSecurity`, possibly `Unknown`); no layer infers it from a name, address
  or signal strength.
- **RAD-I6** Every queue, table and reassembly buffer has a fixed limit, checked
  before allocation.
- **RAD-I7** Every started operation ends with exactly one outcome: success,
  typed failure, or `InDoubt` where the peer may have acted.
- **RAD-I8** Secrets never appear in errors, events, logs or default traces. Key
  types have no `Debug` that prints bytes and are zeroized when dropped.
- **RAD-I9** Replay protection survives reset. Before delivering a frame above
  the stored ceiling for its (key, source), a receiver durably raises that
  ceiling in a block; after a reset it rejects everything at or below it. Where
  a protocol can re-establish freshness (a challenge and response, a rejoin, a
  new key), that may replace the ceiling, and nothing secured is accepted from
  that source until it has happened.
- **RAD-I10** A replay entry is never evicted to make room for a new peer. A
  full table refuses the new peer. An entry goes only when its key is destroyed
  or the caller removes the peer together with its keys.
- **RAD-I11** A key installed with a receive sequence counter `rsc` accepts no
  frame numbered at or below `rsc`.
- **RAD-I12** A link-layer retransmission sends the identical secured bytes. The
  receiver acknowledges the duplicate and does not deliver it again.
- **RAD-I13** After recovering the counter or bond store from a torn write at
  the end of its log, a whole counter block beyond the highest recorded reservation is
  skipped before anything is sent. A rollback that is detected (generation or
  anchor mismatch) retires the keys. A rollback nothing can detect, such as
  restoring an old flash image on a part with no monotonic counter, is a stated
  residual risk.
  After recovery, every replay ceiling also advances by one block, or freshness
  is re-established before anything is accepted.
  Recovery applies to a torn tail only; any other damage is RAD-F2. Rollback
  detection needs an anchor outside the store (a monotonic counter or a separate
  region); an adapter without one reports rollback protection as `not-live`.

**Fail-closed rules**

| Id | Rule |
|---|---|
| RAD-F1 | No entropy, or a failing entropy check (section 7.2): no key generation, no pairing, no join |
| RAD-F2 | A counter or bond store that is unreadable, corrupt or full: stop sending secured frames. If it is unreadable or corrupt, also accept nothing secured until freshness is re-established or the keys are replaced |
| RAD-F3 | A counter near exhaustion: rekey; if rekeying fails, stop |
| RAD-F4 | A public key that is not on the curve, is the identity, or reflects our own: abort pairing |
| RAD-F5 | No silent downgrade. Offered WPA3 is not quietly replaced by WPA2 for a network recorded as WPA3 |
| RAD-F6 | WEP, TKIP and WPS are refused. An open network is joined only when the caller's policy names it |
| RAD-F7 | LE legacy pairing is refused. An LE encryption key shorter than 16 octets is refused |
| RAD-F8 | A reserved bit, unknown critical field or wrong length drops the frame and counts it |
| RAD-F9 | An unexpected controller or firmware reset kills the epoch: every handle returns `Disconnected`; nothing is resumed or retried above the link |
| RAD-F10 | A failed integrity check drops the frame. It is never delivered "for diagnosis" on a data path |
| RAD-F11 | Buffer exhaustion rejects new work with `Busy` or drops with a counter; it never overwrites live state or grows |
| RAD-F12 | Every secured service is built with a policy that states its minimum security level; there is no default. A connection below it, or `Unknown`, is ended; a connectionless frame below it, or `Unknown`, is dropped. Where security is required, 802.15.4 levels 0 (none) and 4 (encryption without integrity) are refused. The minimum applies to application data. Establishment traffic (pairing, handshake, join, beacons) is delivered only to its own state machine, under a deadline, never to the application |
| RAD-F13 | Zigbee permit-join is off by default and, when turned on, closes by itself after at most 254 seconds. A request for unlimited joining is refused |
| RAD-F14 | The well-known default Zigbee trust-centre link key is refused unless the caller's policy names it |
| RAD-F15 | Unauthenticated "Just Works" pairing happens only when the caller's policy allows it for that service |
| RAD-F16 | A new pairing never overwrites a stronger bond (authenticated over unauthenticated, Secure Connections over legacy). The stored bond goes only when the caller forgets it |
| RAD-F17 | Classic fixed-PIN (legacy) pairing is refused |
| RAD-F18 | After Classic encryption starts the host reads the key size and requires 16 octets. A shorter or unreadable size ends the link |
| RAD-F19 | A WPA3 join without protected management frames is refused |
| RAD-F20 | The security element (RSNE) in handshake message 3 must equal the one in the beacon or probe response that was joined; otherwise the handshake is aborted |
| RAD-F21 | On a protected 802.11 link, unprotected fragments, fragments whose packet numbers are not consecutive under one key, and A-MSDU frames are refused |
| RAD-F22 | A build links no vendor library unless the owner-approved exception names it for that chip adapter |
| RAD-F23 | An operation that ended `InDoubt` is never retried automatically |

### 7.2 The entropy check

An `Entropy` adapter returns an error unless **both** hold: the hardware source
is enabled in a mode the chip vendor documents as random (on some chips the
generator is not random while the radio or a dedicated noise source is off),
and health tests (repetition count and adaptive proportion, as in NIST SP
800-90B) passed at start and keep passing. A health failure latches until the
adapter is reopened. Each adapter's documentation states which mode it uses.

### 7.3 Rule, test, mutant

Every test uses fakes and, where air is involved, [RAD01](RAD01-simulated-air.md).

| Id | Test (passes when) | Mutant it must kill |
|---|---|---|
| RAD-I1 | resets at every store call: no (key, nonce) covers two byte strings | counter persisted after use; unknown counter starts at 0 |
| RAD-I2 | a forged high counter, then the genuine frame: the genuine one is delivered | window advanced before the integrity check |
| RAD-I3 | handshake message three repeated: counters keep rising | key reinstalled on every copy |
| RAD-I4 | a key used at a lower level is refused | lookup by peer only |
| RAD-I5 | a backend that does not know reports `Unknown` | reports the requested level |
| RAD-I6 | each limit at limit and limit plus one | checked after insert |
| RAD-I7 | every fault script leaves exactly one outcome per operation | outcome sent again on late reply |
| RAD-I8 | canary secrets absent from errors, events, `Debug` text and traces | derived `Debug` on a key type |
| RAD-I9 | accept frame, reset (X7), replay it: not delivered | replay state held only in memory |
| RAD-I10 | fill the table, add a peer, replay an old peer's frame: peer refused, frame rejected | least-recently-used eviction |
| RAD-I11 | group key with `rsc = n`: frame `n` dropped, `n + 1` delivered | replay counter starts at 0 |
| RAD-I12 | lose an acknowledgement: second transmission is byte-identical and delivered once | frame secured again on retry |
| RAD-I13 | tear every store write: the next counter sent is past a skipped block. Damage the last ceiling record, then replay: rejected. Roll the store back to an older generation while the fake keeps its anchor: the keys are retired | resumes at the last recorded value; recovered ceiling used as is; rollback accepted; anchor stored in the same generation as the store |
| RAD-F1 | source off or stuck output: key generation fails, and still fails after good samples return | register returned without checking; health failure not latched |
| RAD-F2 | store unreadable or full: nothing secured is sent. Corrupt a non-tail ceiling record, then replay an accepted frame: it is rejected, and nothing is sent. Clear the fault: still nothing is accepted until freshness or new keys, then traffic flows | carries on from memory; only the send path is stopped; resumes as soon as the store reads cleanly |
| RAD-F3 | counter at the last block: rekey, else stop | counter wraps |
| RAD-F4 | off-curve, identity and reflected keys abort | curve check skipped |
| RAD-F5 | WPA3-recorded network offering only WPA2 is not joined | falls back to WPA2 |
| RAD-F6 | WEP, TKIP, WPS, unnamed open network refused | open network joined by default |
| RAD-F7 | legacy request and 15-octet key refused | minimum of 7 accepted |
| RAD-F8 | each reserved bit set: dropped and counted | bit ignored |
| RAD-F9 | reset in mid-operation: `Disconnected`, no resend | handle silently reconnects |
| RAD-F10 | bad integrity tag: nothing delivered | delivered with a warning flag |
| RAD-F11 | flood: `Busy` or counted drop, live state unchanged | oldest live entry overwritten |
| RAD-F12 | required link offered `Unknown`, level 0 and level 4: ended or dropped. Pairing from an unencrypted link succeeds, while application data sent before it completes is dropped | `Unknown` treated as sufficient; test for "not level 0" only; data delivered during establishment |
| RAD-F13 | join refused by default and after expiry; unlimited duration refused | window never closes |
| RAD-F14 | default key refused without the policy entry; an R23 dynamic-key request is `Unsupported` | key built in as a fallback |
| RAD-F15 | no-input peer refused under default policy | Just Works accepted when offered |
| RAD-F16 | weaker re-pairing from the same identity leaves the bond | bond replaced by the newest |
| RAD-F17 | PIN request is answered negatively | a default PIN is sent |
| RAD-F18 | key size 7, and a failed read: link ended | read skipped or error ignored |
| RAD-F19 | WPA3 network without protected management frames refused | joined with the capability off |
| RAD-F20 | altered RSNE in message 3 aborts | element not compared |
| RAD-F21 | injected plain fragment, gapped packet numbers, A-MSDU: nothing delivered | mixed fragments reassembled |
| RAD-F22 | default build contains no vendor object; a check of the link inputs says so | adapter links the library by default |
| RAD-F23 | lost reply after effect: one attempt only | retry on `InDoubt` |

## 8. Resource bounds

Defaults, each a constructor parameter with a hard ceiling. "Limit reached" is
always a typed result or a counted drop.

| Resource | Default | Ceiling |
|---|---|---|
| HCI packet accepted | what the controller reports | 4,096 bytes |
| Bluetooth connections | 4 | 16 |
| L2CAP reassembly, per connection | 4 KiB | 64 KiB |
| L2CAP channels per connection | 8 | 32 |
| ATT MTU offered | 247 | 517 |
| GATT attributes, local or discovered | 256 | 1,024 |
| scan results (Bluetooth or Wi-Fi) | 64 | 256 |
| outstanding HCI commands | as the controller's credit allows | 8 |
| 802.11 frame accepted | 2,346 bytes | 2,346 bytes |
| 802.15.4 frame | 127 bytes | 127 bytes |
| 6LoWPAN reassembly buffers of 1,280 bytes | 4 | 16 |
| mesh neighbor / route table | 32 / 64 | 256 / 512 |
| indirect frames held for sleeping children | 8 | 64 |
| pending events per layer | 32 | 256 |
| replay entries (key, source) | 64 | 512 |
| pairings in progress, all peers together (one per peer) | 2 | 4 |
| 802.11 frames being defragmented | 3 | 8 |
| SDP response reassembly; continuation rounds | 4 KiB; 16 | 64 KiB; 64 |
| SDP records, local | 16 | 64 |
| RFCOMM channels per session; frame size | 4; 1,024 bytes | 30; 4 KiB |
| RFCOMM receive credits outstanding per channel | 7 | 255 |
| 6LoWPAN reassembly buffers per source | 1 | 4 |

The failed-pairing delay is global as well as per peer. The failure count and
delay duration are persisted, never a deadline ([DIO01](DIO01-mono-clock.md):
`Ticks` are never persisted); after a reset the full delay starts again, so
neither a new address nor a reset clears it (test: reset partway through the
delay, the next attempt waits the full duration; mutant: delay held in memory,
or a stored deadline reused). A source at its
6LoWPAN quota cannot take another source's buffer (test: one source floods, a
second still reassembles; mutant: one shared pool).

Time bounds: every handshake, join, attach, reassembly and discovery has a
deadline on the injected clock (specified per unit from the protocol's own
timers). Retry counts are finite. No loop waits for a peer without both a
deadline and an attempt count.

## 9. Capabilities

Every crate has a `required_capabilities.json`.

| Crate kind | Declares |
|---|---|
| codecs, cores, crypto, fakes, simulated air | `[]` |
| entropy adapter | `rand:read` |
| key and counter store adapter | read and write of exactly the storage region it is given |
| HCI transport over serial or USB | the one port or device it is given |
| chip radio adapter | the one radio peripheral |

The capability taxonomy (spec 13) has no category for Bluetooth, radio, USB or
serial access ([BT00](BT00-bluetooth-overview.md) records the same gap). Those
adapters must not be declared pure; the taxonomy is extended before they ship.

Transmitting is a regulated act. Real-radio adapters require the caller to pass
a region and power limit; there is no default, and an adapter with none refuses
to transmit.

## 10. Faults

Every port has a fake driven by
[`fault-plan`](DIO00-fault-plan-and-device-link.md) and, for over-the-air
behaviour, by [RAD01](RAD01-simulated-air.md). No test patches anything. Every
row below is tested in two halves: **handling** while the fault lasts, and
**recovery** after it clears.

### 10.1 Catalogue

| Id | Fault |
|---|---|
| X1 | drop |
| X2 | delay |
| X3 | reorder |
| X4 | duplicate, including replay of old frames |
| X5 | corrupt |
| X6 | truncate or lie about a length |
| X7 | controller or firmware reset, adapter removed, power cut |
| X8 | buffer or table exhaustion |
| X9 | timeout: no answer, ever |
| X10 | hostile peer: out-of-order, oversized or forged messages, floods |
| X11 | key rotation, rekey or credential change in mid-traffic |
| X12 | entropy, storage or clock fault |

### 10.2 Per layer

| Layer | Faults | Required handling | Recovery asserted |
|---|---|---|---|
| HCI transport | X1 X5 X6 X7 X9 | framing error resets the transport; command deadline; epoch ends on reset | re-initialise controller, new epoch works |
| HCI host | X3 X4 X8 X10 | command credits respected; unknown events skipped and counted; unmatched completion ignored | next command completes |
| L2CAP, ATT, GATT | X1 to X6, X8, X9, X10 | bounded reassembly; ATT transaction timeout closes the bearer; no second outstanding request | reconnect and rediscover |
| SMP (pairing) | X1 X4 X7 X8 X9 X10 X12 | abort, keys zeroized, attempts rate limited with growing delay; a reset or full table leaves no partial bond | a correct pairing succeeds later |
| RFCOMM, SDP | X1 X4 X6 X8 X10 | credit flow never goes negative; bounded records | new channel carries the stream |
| 802.11 codec | X5 X6 X10 | total parser: typed error, no panic | next good frame parses |
| MLME and join | X1 X2 X9 X10 (forged deauthentication) | deadline per step; reason reported; protected frames checked when negotiated | join succeeds after the fault clears |
| supplicant | X1 X3 X4 X7 X10 X11 X12 | replayed message rejected, no key reinstallation; group rekey applied once; reset discards session keys; entropy fault stops the handshake | traffic flows on a new key |
| 802.15.4 MAC | X1 to X5, X8, X9, X10 | bounded retries with backoff; duplicate suppression by sequence and source; busy channel reported; forged acknowledgements and association floods bounded | delivery resumes when the channel clears |
| 802.15.4 security | X4 X5 X7 X11 X12 | RAD-I1, RAD-I2; after reset, old frames rejected (RAD-I9); counter store fault stops sending | store repaired: sending resumes with higher counters |
| 6LoWPAN | X1 X3 X4 X6 X8 | overlapping or lying fragments discard the datagram; reassembly deadline | next datagram reassembles |
| Thread routing and MLE | X1 X7 X10 X11 X12, node churn, partition | stale neighbors expire; leader loss handled; no permanent loop; key rotation accepts only the current and next key; storage or entropy fault stops attach | partitions merge; nodes reattach on the new key |
| Zigbee NWK and APS | X1 X4 X8 X10 X11 X12, churn | route failure reported; duplicate APS frames dropped; network key switch applied once; storage or entropy fault stops joining and sending | route rediscovered; rejoin works |
| radio adapter | X7 X9 X12 | every wait on the chip has a deadline; reset detected and reported; a call that never returns is ended by the watchdog | adapter reopened |
| bond and counter store | X7 X8 X12: torn write, full, rollback, corruption | old or new record, never mixed; full refuses; after log recovery a counter block is skipped and every replay ceiling advances a block or freshness is re-established; detected rollback retires keys (RAD-I13); corrupt: nothing sent or accepted (RAD-F2) | sending resumes above every value used before; frames accepted before are still rejected; after freshness is re-established or keys are replaced, traffic flows |

## 11. Conformance and evidence

### 11.1 One suite per port, shared by real and fake

For each port there is a conformance suite written against the trait only. It
runs against the fake, against the adapter over the simulated air, and, by hand,
against real hardware.

- A suite reports how many cases ran, failed and were skipped. **Zero cases run
  is a failure.** A skipped case is reported as `not-run`, never `pass`.
- The suite must reject deliberately broken adapters kept beside it (one per
  rule), so that the suite itself is tested.
- A hardware run is recorded with chip, firmware version and date. A passing
  fake proves nothing about hardware; recorded traces replayed against the fake
  ([#23401](https://github.com/adhithyan15/coding-adventures/issues/23401)) are
  what connects the two.

### 11.2 The bar per layer

| Layer | External vectors and oracles | Fuzz target (E4) | Proof candidates (E5) |
|---|---|---|---|
| crypto bricks | section 6.3 | inputs and lengths | constant-time shape; block arithmetic |
| codecs (HCI, 802.11, 802.15.4, 6LoWPAN) | specification examples; real captures reviewed for secrets | every decoder | round trip and length bounds over bounded input |
| handshakes (SMP, supplicant, MLE security) | specification sample data | message sequences | state machine: no key use before confirmation |
| transport protocols (L2CAP, RFCOMM, APS, MAC) | interop against an independent implementation where one is available, for example OpenThread ([#23419](https://github.com/adhithyan15/coding-adventures/issues/23419)) | byte-decoded operation sequences against a reference model | credit and window arithmetic |
| whole stack | seeded multi-device runs on RAD01 | fault scripts | none |

Every crate also meets the repository bar: coverage well above 80% (95% target
for these libraries), numbered properties each with a mutant that must fail,
hostile-input tests, a capability check, and an assurance report that says
`not-yet-provable` or `not-live` where that is the truth
([VER00](VER00-verified-shipping-program.md)). Lessons: fuzzing here is
black-box, without coverage instrumentation, and is labelled so.

### 11.3 Cross-cutting properties

| Id | Property | Mutant it kills |
|---|---|---|
| RAD-P1 | over any fault script, no (key, nonce) pair covers two different byte strings, across resets | counter persisted after use |
| RAD-P2 | a replayed or altered secured frame is never delivered | replay window updated before the integrity check |
| RAD-P3 | a replayed handshake message never reinstalls a key | install on every message three |
| RAD-P4 | every operation ends by its deadline on the simulated clock | an unbounded retry |
| RAD-P5 | every buffer stays within its limit under flood | limit checked after insert |
| RAD-P6 | a byte stream read without error is a prefix of what was sent (acknowledged modes); with no faults it is all of it | a dropped fragment goes unnoticed |
| RAD-P7 | after faults stop, a new epoch reaches a working link | a stuck state after reset |
| RAD-P8 | the negotiated security reported equals the security used | reports the requested level |
| RAD-P9 | secrets given to a run appear nowhere in its errors, events or default trace | a debug format of a key |
| RAD-P10 | the same application test passes over an OS-shaped fake and over our stack on RAD01 | our adapter leaks a different error or acknowledgement meaning |
| RAD-P11 | no decoder panics or over-reads on any input | a length trusted from the frame |

## 12. What v1 leaves out

Each is refused with `Unsupported`, not half-done.

| Area | Left out |
|---|---|
| Bluetooth LE | Mesh, LE Audio and isochronous channels, extended and periodic advertising, coded PHY, legacy pairing (refused), GATT caching |
| Bluetooth Classic | audio and other profiles beyond the serial port, scatternet |
| Wi-Fi | our own access-point mode, enterprise (802.1X) authentication, WPS (refused), peer-to-peer, mesh, fast roaming, software frame aggregation |
| 802.15.4 | beacon-enabled mode and guaranteed time slots |
| Thread and Zigbee | border router, Green Power, touch-link commissioning (refused), Zigbee R23 dynamic link keys (Curve25519), certification of any kind |
| all | real-time guarantees we have not measured; certification marks |

Temporary-access-point provisioning
([#23380](https://github.com/adhithyan15/coding-adventures/issues/23380)) uses a
chip's own access-point mode behind a separate port until ours exists.

## 13. Climbing order

Simplest first. Each row is usable and tested on the simulated air before the
next starts; hardware follows when a board is in hand. The ESP32 adapter issues
in steps 2, 3 and 5 wait for the owner's answer on linked vendor libraries
(RAD-F22).

| Step | What | Issues |
|---|---|---|
| 0 | this spec; simulated air; chip port spec | [#23359](https://github.com/adhithyan15/coding-adventures/issues/23359), [#23360](https://github.com/adhithyan15/coding-adventures/issues/23360), [#23395](https://github.com/adhithyan15/coding-adventures/issues/23395) |
| 1 | codecs: 802.15.4, HCI, 802.11; crypto C1 | [#23408](https://github.com/adhithyan15/coding-adventures/issues/23408), [#23363](https://github.com/adhithyan15/coding-adventures/issues/23363), [#23370](https://github.com/adhithyan15/coding-adventures/issues/23370), [#23427](https://github.com/adhithyan15/coding-adventures/issues/23427) |
| 2 | 802.15.4 MAC and radio drivers | [#23409](https://github.com/adhithyan15/coding-adventures/issues/23409), [#23416](https://github.com/adhithyan15/coding-adventures/issues/23416), [#23417](https://github.com/adhithyan15/coding-adventures/issues/23417) |
| 3 | Bluetooth LE host: transports, L2CAP, GATT, pairing (C2, C3) | [#23361](https://github.com/adhithyan15/coding-adventures/issues/23361), [#23366](https://github.com/adhithyan15/coding-adventures/issues/23366), [#23368](https://github.com/adhithyan15/coding-adventures/issues/23368), [#23396](https://github.com/adhithyan15/coding-adventures/issues/23396) |
| 3b | Bluetooth Classic, independent of steps 4 and 5 | [#23369](https://github.com/adhithyan15/coding-adventures/issues/23369) |
| 4 | Thread and Zigbee (C4, C6) | [#23410](https://github.com/adhithyan15/coding-adventures/issues/23410) to [#23415](https://github.com/adhithyan15/coding-adventures/issues/23415), [#23418](https://github.com/adhithyan15/coding-adventures/issues/23418), [#23419](https://github.com/adhithyan15/coding-adventures/issues/23419) |
| 5 | Wi-Fi supplicant and one chip (C5, C6) | [#23371](https://github.com/adhithyan15/coding-adventures/issues/23371), [#23372](https://github.com/adhithyan15/coding-adventures/issues/23372), [#23397](https://github.com/adhithyan15/coding-adventures/issues/23397), [#23402](https://github.com/adhithyan15/coding-adventures/issues/23402), [#23403](https://github.com/adhithyan15/coding-adventures/issues/23403) |
| 6 | long-range and other links; our own LE link layer | [#23420](https://github.com/adhithyan15/coding-adventures/issues/23420), [#23404](https://github.com/adhithyan15/coding-adventures/issues/23404) |
| 7 | software-defined radio | [#23405](https://github.com/adhithyan15/coding-adventures/issues/23405) |

The long-term capstone that climbs on these is
[#23421](https://github.com/adhithyan15/coding-adventures/issues/23421).

## 14. Divergences and open questions

**Divergences from earlier documents**

1. [#23358](https://github.com/adhithyan15/coding-adventures/issues/23358) lists
   Bluetooth first. Section 13 starts with 802.15.4: its frames are small, its
   codecs already exist, and it needs one new primitive.
2. [D24](D24-ieee802154.md) plans an `ieee802154-sim` package. The simulated air
   of [RAD01](RAD01-simulated-air.md) takes that role for every radio. D24's
   `-mac` and `-radio` packages keep their names; the radio trait is
   `Ieee802154RadioPort`, and on hardware with automatic acknowledgement or
   CSMA-CA the MAC must not repeat them.
3. **Blockers in the existing `ieee802154-security` crate.** It must not protect
   a real network until all are fixed, in step 2:

   | Blocker | Contradicts | Test (mutant is today's code) |
   |---|---|---|
   | `Aes128Key` derives `Debug` (and `Copy`) and is not zeroized | RAD-I8 | canary key absent from `Debug` text; wiped on drop |
   | an unknown outgoing counter starts at 0, and a restore can lower one | RAD-I1 | unknown key refuses to send; restore never lowers |
   | the nonce writes address and counter little-endian | interoperability | IEEE 802.15.4 nonce vectors and Zigbee nonce vectors, **each checked separately**; the two layouts need not be the same, and neither is assumed from the other |
   | encryption uses the table-based AES entry point | constant time | built on `aes-ccm` |
   | `ReplayWindow` advances when asked and is not persisted | RAD-I2, RAD-I9 | only an authenticated frame can advance it; reset then replay rejected |
4. [BT02](BT02-bluetooth-backends.md) says boards wait for a Rust host stack.
   This is that stack.
5. The link specs have no Wi-Fi control interface.
   [DIO07](DIO07-edge-uplinks.md)'s `Bearer` only observes and raises or lowers
   a link. `WifiStation` is new here and needs its own DIO-level definition.
6. [BT01](BT01-bluetooth-interfaces-and-links.md)'s `GattServer` has no
   `security()`, so a peripheral cannot satisfy RAD-I5, RAD-P8 or RAD-F12. BT01
   needs a per-central security report. Until then a peripheral reports
   `Unknown`, and a service that requires security is refused.

**Open questions**

| Question | Default until decided |
|---|---|
| Rust-only rule versus vendor radio libraries: ESP32 radio needs linking the vendor's binary libraries, which the no-C-link rule of BT02 excludes | **not linked until the owner confirms** an exception (RAD-F22); if confirmed, only inside chip adapter crates, listed per chip |
| Which boards first | nRF52840 (registers documented) and one ESP32-C6; owner to choose and buy |
| Classic devices that only offer fixed-PIN pairing | they cannot be used (RAD-F17) |
| Access to and terms of the Thread, Zigbee and Bluetooth specifications and their vectors | settled in [#23407](https://github.com/adhithyan15/coding-adventures/issues/23407); nothing is vendored |
| External review of constant-time code for P-256, SAE and EC-JPAKE | none yet; claims say "unreviewed" |
| Can real-time deadlines of our own LE link layer be met with a sans-I/O core | measured in [#23404](https://github.com/adhithyan15/coding-adventures/issues/23404); the time-critical reply may move into the driver |

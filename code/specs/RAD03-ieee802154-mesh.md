# RAD03: the 802.15.4 mesh stack — MAC, 6LoWPAN, Thread, Zigbee

| Field | Value |
|---|---|
| Subject | low-power mesh networking on IEEE 802.15.4, as separate bricks from the radio port up to Thread and Zigbee |
| Issue | [#23407](https://github.com/adhithyan15/coding-adventures/issues/23407). Tracking: [#23406](https://github.com/adhithyan15/coding-adventures/issues/23406) |
| Builds on | [RAD00](RAD00-radio-stacks.md) (rules RAD-I, RAD-F), [RAD01](RAD01-simulated-air.md) (the air and its 802.15.4 profile), [RAD02](RAD02-radio-chip-ports.md) (`Ieee802154RadioPort`, `FlashRegion`, clock, entropy), [PRV00](PRV00-device-provisioning.md), [VER00](VER00-verified-shipping-program.md) |
| Refines | [D24](D24-ieee802154.md), [D25](D25-zigbee-stack.md), [D27](D27-thread-stack.md) |
| Status | **Specification only.** Some codecs exist (section 3). No MAC, mesh, commissioning or security-layer integration named here exists. Nothing has been run on hardware |

Some documents under "Builds on" may merge after this one; until then those
links do not resolve. Values that must be checked against a standard before code
relies on them are listed in section 14. Statements here about what a standard
does are from memory until checked against its text and vectors.

## 1. What and why

Battery sensors and switches need a network that reaches across a building,
survives a node going away and lets a device sleep almost all the time. IEEE
802.15.4 provides the radio and the frame; Thread and Zigbee are two different
networks built on it. This spec lays the stack out so that each layer can be
built, faulted, tested and replaced on its own.

```text
   application                                     application
      | UDP PacketLink                                 | PacketLink (address, endpoint, cluster)
   thread-commission                               zigbee-zcl   zigbee-zdo
   thread-mesh  (routing, leader, partitions)          \          /
   thread-mle   (links, attach)                         zigbee-aps   (+ APS security)
   IPv6/UDP     (a separate brick, narrow port)         zigbee-nwk   (+ NWK security, routing)
   sixlowpan    (IPv6 compression, fragments)
      \                                                   /
       +------------ MacData  +  MacManagement ------------+
                          ieee802154-mac  <-> ieee802154-security <-> CounterStore
                          ieee802154-core (frame codec)                  |
                                  |                                  FlashRegion (RAD02)
                      Ieee802154RadioPort (RAD02)
                   vendor driver | our register driver | fake on RAD01
```

A device runs Thread **or** Zigbee on one radio in v1, not both.

## 2. Rules for every layer

1. Sans-I/O: `handle(input, now) -> outputs` and `next_deadline()`. No thread,
   socket, timer or random source of its own (RAD00 section 3.1).
2. `no_std + alloc`, `#![forbid(unsafe_code)]`.
3. A layer takes only the interface beneath it, plus injected clock, entropy,
   key and store ports. No layer reaches around another.
4. Every table, queue and buffer has a fixed limit checked **before** any state
   changes or memory is taken. Full means a typed refusal or a counted drop.
5. Every operation ends exactly once, by a deadline and a finite retry count.
6. Parsers are total: typed error, never a panic or over-read. Reserved bits and
   unknown critical content drop the frame and count it (RAD-F8).
7. Bytes are unauthenticated until a security check says otherwise, and each
   delivery carries its `LinkSecurity`, possibly `Unknown` (RAD-I5, RAD-F12).
8. Secrets are zeroized and never appear in errors, events or `Debug` (RAD-I8).
9. No product model (smart-home entities and the like) inside a protocol brick;
   mappings live above.
10. MAC management and data are separate interfaces, so a layer that sends
    datagrams does not also hold a second data path. IPv6 and UDP are owned by a
    separate brick (section 17, decision 4); the mesh defines only a narrow
    datagram port. The datagram port carries the link source and
    `LinkSecurity`, and takes a security request. MLE and commissioning send
    through that port and take
    `MacManagement`, never `MacData`.

## 3. What exists, and what each brick adds

| Crate on `origin/main` | Holds | The brick must add |
|---|---|---|
| `ieee802154-core` | MAC frame parse and encode, auxiliary security header, beacon payloads | 2003/2006/2015 rules, information elements, strict bounds, fuzzing ([#23408](https://github.com/adhithyan15/coding-adventures/issues/23408); it extends this crate, no second codec) |
| `ieee802154-security` | CCM*, nonces; on a branch for [#23433](https://github.com/adhithyan15/coding-adventures/issues/23433): counter leases, sealed send paths, authenticated replay guard, redacted keys | section 6 |
| `sixlowpan` | dispatch, IPHC parsing, UDP NHC, fragments, reassembly | full compression and decompression, bounds below |
| `thread-mle` | MLE messages, TLVs, attach primitives | security, timers, attach machine |
| `zigbee-nwk`, `-aps`, `-zdo`, `-zcl` | frame codecs, tables, mappings | security, joining, routing, fragmentation |

New: `ieee802154-mac`, `thread-mesh`, `thread-commission`. Converting existing
crates to `no_std` is part of their bricks.

## 4. Frame codec

Parses and encodes MAC frames of at most **127 bytes** including the frame check
sequence. Versions 2003, 2006 and 2015 are told apart by the frame control field
and each is parsed by its own addressing rules. Information elements are a
bounded list (at most 16); an element's declared length never exceeds what
remains. A frame that cannot be re-encoded to the same bytes is not accepted for
security processing; authentication is always over the **received** bytes.

## 5. MAC

### 5.1 Interface

```rust
pub enum MacDataRequest<'a> {                      // interface MacData
    Data { handle: u8, to: MacAddress, payload: &'a [u8], security: SecurityRequest,
           ack: bool, indirect: bool },
    Purge { handle: u8 },
}
pub enum MacDataEvent<'a> {
    Confirm { handle: u8, status: MacStatus },   // exactly one per accepted request
    Data { from: MacAddress, to: MacAddress, payload: &'a [u8],
           security: LinkSecurity, rssi: i8, quality: u8 },
}
pub enum MacManagementRequest {                    // interface MacManagement
    Scan { kind: ScanKind, channels: ChannelMask },          // energy, active
    Associate { coordinator: MacAddress, capability: u8 },
    AssociateResponse { device: u64, short: u16, status: AssociationStatus },
    Disassociate { device: MacAddress },
    Poll { parent: MacAddress },
    Start { pan: u16, channel: u8, short: u16 },
}
pub enum MacManagementEvent {
    Beacon { .. }, AssociationRequest { .. }, PollReceived { .. },
    Done { status: MacStatus },                  // exactly one per accepted request
}
pub enum MacStatus { Success, NoAck, ChannelAccessFailure, TransactionExpired,
                     TransactionOverflow, NoData, SecurityFailed, CounterUnavailable,
                     Purged, RadioFault, Cancelled }
```

Thread and Zigbee see only these two interfaces.

### 5.2 Channel access, acknowledgement, retry

- Unslotted CSMA-CA: a random number of backoff periods, a clear-channel check,
  a growing exponent, a bounded number of attempts. Randomness is injected;
  constants are item V1.
- An acknowledgement is matched on sequence number (and address where the frame
  version carries one). No match by the deadline: retransmit the **identical**
  secured bytes (RAD-I12) up to a bounded count, then `NoAck`.
- Seal at first transmission, not at enqueue. At most one sealed unacknowledged
  frame at a time across all destinations; no broadcast is sealed while one is
  outstanding. Counters then leave in the order they were taken. The hold ends
  when the link retry cycle ends. On `NoAck` the sealed bytes are discarded; a
  later attempt, including the next poll, seals the plaintext again with a new
  lease and the same MAC sequence number. The cost: a frame that goes
  unacknowledged holds back other secured sends for its retry cycle (section
  17, decision 6). If only the acknowledgement was lost, the resealed frame can
  be delivered twice when the receiver's duplicate entry has gone.
- The capability record of the radio port says whether hardware does CSMA-CA,
  acknowledgements or retries. The MAC does exactly what the hardware does not.
- Duplicate suppression: the last sequence number per source, at most 32
  sources, expiring. A duplicate is acknowledged and not delivered. Secured
  frames enter the duplicate table only after they open. A MAC-unsecured frame
  is a duplicate only if its bytes also match the recorded frame.
- Acknowledgements are unauthenticated: `Success` means a radio answered, not
  that a layer above acted. A forged acknowledgement can hide a loss; layers
  that need certainty acknowledge end to end.

### 5.3 Association and indirect transmission

- Scan results are bounded (32 networks). Association is a request, a poll and a
  response, each with a deadline. A coordinator accepts at most 4 pending
  associations; address allocation never gives one address to two devices.
  An association that the network layer does not authenticate expires.
- Association frames are unauthenticated in the base MAC. Nothing they grant is
  trusted until the network layer above authenticates the device.
- A parent holds frames for a sleeping child: at most 8 per parent and 2 per
  child, each expiring. It sets "frame pending" in the acknowledgement to that
  child's poll and sends one frame per poll.
- A forged poll must not drain a secured child's frames: a held frame is removed
  only when acknowledged after a poll that authenticated. Otherwise it stays
  and expires. Which polls can be authenticated is to verify (V21).
- **The pending bit** is RAD02 §5.1's: the MAC uses `set_pending` and
  `set_pending_all`, and sets the entry before treating a frame as queued. A
  full table returns `TooLarge`; the MAC then sets all until the entry fits. A
  new epoch starts with all set, and `acked_pending` showing a clear bit while
  data waits keeps the data queued. Where `set_pending` is `Unsupported` every
  poll is answered with the bit set; a radio that cannot do that serves no
  sleepy children.

### 5.4 Security

| Step | Rule |
|---|---|
| send | `counters.reserve_next(extended address)` gives a **lease**; the lease is consumed by `seal_frame` (or `seal_zigbee`); no lease, no frame: `CounterUnavailable` |
| retry | within one retry cycle the sealed bytes are kept and resent, never sealed again; after `NoAck` they are discarded and a later attempt seals again (section 5.2) |
| receive | only for a known neighbor with a key: `IncomingReplayGuard::open_frame(bytes, key, minimum_level)` |
| ceiling | before delivering a frame above the stored ceiling for its (source, key), persist a new ceiling `counter + block` (RAD-I9) and deliver only after `Committed { sealed: true }` |
| boot | `restore` each stored ceiling before receiving |

- The guard only advances after authentication (RAD-I2). Its table is unbounded
  in itself, so the MAC admits a new source only if its own neighbor table has
  room, and never evicts an entry to make room (RAD-I10).
- After a reboot, genuine frames at or below the ceiling are refused until the
  sender passes it, or until the layer above proves freshness (MLE challenge and
  response). A freshness proof under the same key sets the window floor to the
  proven counter.
- Ceilings are kept through the injected `ReplayCeilingStore`, the
  **replay-ceiling profile** of [RAD02](RAD02-radio-chip-ports.md) section
  6.4.11. **One record holds the whole table**: an entry per sender, key
  identifier and key check value, with the check values of accepted and retired
  keys and the floors below, so a retirement and its entries change together. It uses `keep_fallback = false` and its own
  sub-region, withheld from reset code. Per entry the ceiling never decreases.
  An entry is removed only by a committed retirement write, and its ceiling is
  enforced until then. After an open that reports `recovered: true`, every
  ceiling it holds is advanced by a whole block before anything is received
  (RAD-I13).
- A sender with no entry is refused. The replay check never accepts it. The only
  way to an entry is admission, and all of these hold: (a) the frame
  authenticates under a key that is accepted and not retired; (b) no retirement
  record in the same record covers that key; (c) where the protocol has a
  freshness exchange, it has succeeded, and the entry starts at the proven
  counter; otherwise the entry starts at the frame's counter; (d) the table has
  room (and, for a neighbor-scoped key, so does the neighbor table); (e) the
  table with the new entry and every other entry returned
  `Committed { sealed: true }` before anything from the sender is delivered. A
  full table refuses. The caller's policy decides when an entry may be created;
  it never creates one for a retired key. Keys are identified by a one-way check
  value of the key itself, not by a sequence number that wraps; a window and its
  entry are identified by sender, key identifier and that key's check value, so
  installing a key whose check value is already recorded reuses its entries, also
  after leave, factory reset and rejoin. Retirement is always of a whole key: one
  write removes all its entries and adds its retirement record, so neither exists
  without the other. No entry is removed while its key is accepted, not even for
  a removed peer. A protocol layer that bounds the retired list states what it
  gives up. Without a freshness exchange, a device with no entry accepts any
  captured frames of that sender replayed in rising counter order, each once,
  until the genuine sender's counter passes them.
  - Thread: admission also needs a successful freshness proof, and the entry
    starts at the proven counter.
  - Zigbee: admission rests on the first authenticated frame, with the residual
    stated above.
- A window in memory may be dropped only if that source must then prove
  freshness before anything is delivered; its stored entry and ceiling remain.
- Thread: until a source proves freshness, only the MLE challenge and response
  from it are processed; they lead to admission and deliver nothing else. An
  advertisement from an unproven source may trigger a rate-limited challenge;
  nothing else in it is used. Zigbee: admission rests on the first
  authenticated frame. Until a higher genuine counter is accepted, an attacker
  may replay every captured frame of that source under that key, in increasing
  counter order, each once. Zigbee entries are never dropped while their key is accepted, including across
  factory reset. Zigbee's table is sized per key generation, and a full table
  refuses new peers. That Zigbee has no freshness handshake is to verify (V21).
- A corrupt, unreadable or unexpectedly blank ceiling store means nothing
  secured is accepted from any source until it is re-provisioned (RAD02 6.4.11,
  re-provisioning; RAD-F2). The first table has a header and no entries, so it
  is not the empty record.
  For the replay-ceiling store, re-provisioning requires the operator's
  attestation that every key under which this device accepted a secured frame,
  including the link keys that protect key transport, is replaced; a new extended
  address alone is not enough. The tool removes those keys before it erases the
  region, and the retirement records are lost with it, so the old keys, and any
  link key that could deliver them again, must not be installed again.
- **Radio hardware encryption is never used.** Frames are sealed and opened only
  by `ieee802154-security`, so nonces and counters have one owner.
- The minimum level has no default. Levels without integrity are refused where
  security is required. Application data is never accepted unsecured.
- Leave and factory reset never drop ceilings. A key is retired by operator
  attestation, or when the key sequence has moved past it so that it is no
  longer accepted. Before its ceilings are dropped, the retirement is committed
  to the ceiling store, which reset never touches, and a retired key is never
  installed again. A window and its entry are identified by sender, key
  identifier and that key's check value, so a new key under a reused identifier
  starts a new window.
- A link-key update after join does not retire the install-code link key; its
  entry is kept, so the device can rejoin after factory reset. Retirement by
  sequence applies to network keys only.
- Thread: the ceiling store holds a floor on the full key sequence; a key below
  the floor is refused. That enforces "never installed again". The floor is kept
  per network-key check value, in a bounded list like Zigbee's; a new network
  key starts its own floor. Residual: a network key that has fallen off the
  list can be reinstalled with no floor, and frames captured under it can then
  be accepted again.
- Zigbee: the key sequence number wraps, so the ceiling store keeps a bounded
  list (at most 8) of check values of retired keys, one-way values that do not
  reveal the key. A Transport-Key that matches one is refused, also after a
  factory reset, so a replayed old Transport-Key cannot reinstall a retired key.
  Residual: the list holds 8. A key that has fallen off it can be reinstalled
  by a replayed Transport-Key after a factory reset, and frames captured under
  it can then be accepted again.

### 5.5 The counter store

`FrameCounterStore` (`load`, `compare_and_store`) is implemented over RAD02's
`RotatingStore` as the **counter region profile**,
[RAD02](RAD02-radio-chip-ports.md) section 6.4.11. That section defines the
store's settings, the separate sub-region and who holds its handle, the raise
and reserve at every open, reserving ahead, when format may be applied again
and what no reset path may touch. So leave, factory reset, rekey and recommissioning never erase or
reformat the record (RAD-I13).

This spec adds the policy:

- One counter per source address is shared by **all** keys and layers (MAC, MLE,
  Zigbee NWK and APS), which is safe because it only rises.
- If the record is lost or exhausted (`Full`), the device sends nothing secured
  under that extended address. Format is applied again only with a new extended
  address, or after the operator attests that every key this address sent under
  is replaced.
- The record is first created only by an explicit provisioning step, for an
  extended address that has never sent a secured frame or under that same
  attestation. An empty record yields no counter until provisioned. Provisioning
  after first manufacture needs the same attestation or new address as a lost
  record.
- Counter service mapping (RAD02 6.4.11, counter region): at the first load
  after open the adapter commits `S + R` and returns it; the service's first
  `compare_and_store` is the `S + 2R` reserve; the service's block size equals
  `R`. Later loads in the same open commit nothing.
- Provisioning again is RAD02 6.4.11's re-provisioning operation and nothing
  else: a tool outside the field firmware erases the whole region, verifies it
  blank, formats and makes the first write. No firmware reset path holds it.
- The reservation block defaults to 1,024, trading flash wear against values
  skipped per restart.

### 5.6 Unsecured input

Unsecured frames are accepted only for: beacons/scan, association, MLE
discovery, joiner DTLS on the joiner port, Zigbee join/rejoin and initial
Transport-Key. Each goes only to its state machine, under a deadline and rate
limit, never to routing or application. A joiner router relays only to the
commissioner, with bounded sessions. The initial Transport-Key is APS-secured
under the install-code link key and accepted only while no network key is held.

A MAC-unsecured data frame goes only to the Zigbee NWK parser, or through
6LoWPAN's unsecured class to the MLE or joiner port. That layer delivers it only
after its own security check, or if it is one of the listed kinds. The list and
its rate limit apply to frames with no security at any layer.

Residual: an attacker can occupy the single unsecured reassembly buffer and
delay joins. Which of these frames each standard sends unsecured, and at which
layer it secures them, is to verify (V21).

## 6. What `ieee802154-security` still lacks for this stack

The lease API is used as it is. These are gaps to be closed **in that crate**
(never by taking raw CCM* from `hazmat` in a protocol brick):

| Id | Gap | Required shape | Needed by |
|---|---|---|---|
| S1 | `seal_frame` always writes an extended source address | The nonce address comes only from the lease; the caller chooses just the header's short address. | MAC, Thread |
| S2 | `open_frame` takes the source from the frame | The extended address comes from the authenticated neighbor table; the window is keyed by it. | MAC, Thread |
| S3 | no send or receive path for MLE's security layout | `seal_mle` spends a lease; `open_mle` owns replay; address inputs and associated data per V4. | Thread MLE |
| S4 | `seal_zigbee` has no matching open with replay protection | Open accepts a caller-bound extended address when the frame omits it; the security level comes from local network policy, never the received bits. | Zigbee NWK and APS |
| S5 | 2015 frames with information elements and encrypted command frames are refused | Counter suppression and 5-byte counters stay refused. | Thread features using them |
| S6 | the crate is `std` | `no_std` | bare metal |
| S7 | no key derivation | Thread MAC and MLE keys, and Zigbee key-transport, key-load and install-code keys, are derived in the security crate. | Thread, Zigbee |
| S8 | `IncomingReplayGuard::open_frame` currently accepts an absent source and must change | an absent window is refused; authentication without admission, and a separate admit that the caller invokes only after the admission write committed | Thread MLE, Zigbee |

Keys are handed to layers as **handles per purpose** (MAC, MLE, NWK, APS, key
transport, key load, install code); a handle for one purpose cannot be used for
another.

Until S1 and S2 exist, no claim of interoperating with another Thread
implementation can be made. Until the branch merges, nothing secured is built.

## 7. 6LoWPAN

`MeshDatagram` is its upward interface: send and receive whole IPv6 datagrams of
up to **1,280 bytes** between link addresses. Each received datagram carries the
link source and `LinkSecurity`; each send takes a security request.

- IPHC and UDP header compression (RFC 6282) and fragmentation (RFC 4944).
  Compression contexts come from the network layer; an unknown context id drops
  the datagram. An elided UDP checksum is refused.
- Reassembly is separate per security class; unsecured input cannot touch,
  discard or exhaust secured buffers. Within a class it is keyed by (source,
  destination, size, tag): at most 4 secured buffers and 1 unsecured, each of
  1,280 bytes, 1 per source; a source at its quota cannot take another's.
- Decompressed headers plus payload never exceed the declared size or 1,280;
  extension-header and nested-IPv6 depth is bounded (at most 8 extension headers
  and one IPv6 header inside another).
- A declared size above 1,280 or a fragment outside it drops the datagram.
  Overlapping or conflicting fragments discard the whole datagram; an identical
  duplicate is ignored. Non-final fragments must be multiples of 8 bytes.
- A buffer is freed at its deadline (default 5 s, never above the RFC's limit),
  counted from the first fragment and not extended by later ones.
- A fragmented datagram mixes no classes: an unsecured fragment never joins a
  secured datagram, and the delivered level is the weakest of its fragments.
- Mesh-under forwarding and fragment forwarding are not used in v1.

## 8. Thread

### 8.1 MLE and attach

Device roles: detached, sleepy end device, end device, router-eligible end
device, router, leader. Attach: parent request, parent responses (bounded to 8
candidates), child id request, child id response, each with challenge and
response where the specification requires it. Parent choice is deterministic for
the same inputs. A lost parent leads to re-attach with exponential back-off and
jitter, never a tight loop. MLE is secured with keys derived from the network
key and key sequence (V4); only the current and next sequence are accepted
(whether the previous one must be is V15). The key sequence is persisted before
use and never decreases. It advances only on an authenticated trigger, subject
to the guard time (V15).
Children: at most 32 per router; neighbor table 32.

### 8.2 Routing, leader, network data, partitions

- Router ids are assigned only by the leader, at most one holder each, and reused
  only after the specification's delay.
- Route tables (at most 64 entries) come from authenticated advertisements from
  neighbors only. A route has a cost and an age; stale entries expire; hop limit
  bounds loops.
- Network data has a version; a node applies only a newer one (with the
  specification's wrap-around comparison, V5). It is bounded (254 bytes).
- **Partitions.** Losing the leader forms a new partition after a timeout. Two
  partitions that hear each other merge by the specification's ordering (V6);
  every node reaches the same choice. A rejoin never resets a frame counter.

### 8.3 Commissioning and joining

A new device (joiner) proves knowledge of a short secret to a commissioner,
possibly through a router that relays it, and then receives the network
credentials. Thread specifies DTLS with EC J-PAKE for this (V7).

| | PRV00 provisioning | Thread commissioning |
|---|---|---|
| Key exchange | SPAKE2+ (augmented) | EC J-PAKE (balanced): both ends hold the secret |
| Device stores | a verifier, not the secret | the secret |
| Carrier | our records over serial, BLE or SoftAP | DTLS over UDP, relayed through the mesh |
| Code format | PRV00 section 11 | the specification's alphabet and length (V8), which may differ |
| Result | Wi-Fi credentials, trial then commit | Thread operational dataset |

What carries over: the secret is unique and random; a window that only a
physical action opens; **both the joiner and the commissioner charge an attempt,
durably, before sending anything that lets the peer test a guess**; persisted
back-off; one session at a time;
credentials take effect only after the device has attached, and the old state is
restored if it does not. The PRV00 QR payload is reused only if it can carry a
conforming secret (#23393, #23413 decide after V8).

**Commissioner authorisation.** Only a device that already holds the network
credentials, was made commissioner by an explicit local action or configuration,
and is the only active one may accept joiners. How the network grants and
revokes that role is to verify (V21).

**Network-key delivery.** The network key is sent only after the handshake has
confirmed both ends, and never unprotected: inside the DTLS session, or by a
joiner-router step protected with a key derived from it (which one is V18). A
relay sees ciphertext.

**Keys at rest are not protected** (`not-live`: they are stored unencrypted).
Anyone who reads the flash obtains the network key and link keys; replacing them
is the only recovery. PRV00 itself may instead
deliver the operational dataset to a device reachable by serial or BLE; that is
a separate composition, not Thread commissioning.

## 9. Zigbee

- **NWK.** Frame codec, tree-free address assignment (stochastic, with conflict
  detection), neighbor, route and route-discovery tables (32, 64, 8), mesh and
  many-to-one routing, route repair, broadcast with a bounded transaction table,
  join, rejoin and leave. Radius bounds every frame.
- **Security.** NWK frames under the network key, APS frames under link keys,
  through `seal_zigbee` and its matching open (S4). Incoming counters are tracked
  per (source, key), bounded, never evicted. A network key change is staged and
  switched once, on the switch command.
- **Trust centre.** Join is off by default and closes by itself within 254
  seconds (RAD-F13). Install codes are required by default. The well-known key is
  a documented hazard: anyone listening learns the network key; v1 does not allow
  it (section 17; RAD-F14 lets a policy name it). After a join the trust centre
  updates the device's link key. A ZDO permit-join never overrides trust-centre
  policy. Transport-Key, Switch-Key and Remove are accepted only APS-secured
  under the trust-centre link key, from its address. A key or sequence already
  held changes nothing and resets no window. Unsecured trust-centre rejoin is
  refused unless the device has a unique link key. The initial Transport-Key is
  APS-secured under the install-code link key and accepted only while no network
  key is held. (These command rules are to
  verify against the standard, V21.) Touchlink is
  refused. Dynamic link key establishment in the newest revision is
  `Unsupported`.
- **APS.** Delivery, acknowledgement with retries, duplicate rejection, groups,
  binding (32 entries), fragmentation with bounded reassembly (1 KiB, one per
  source, deadline).
- **ZDO and ZCL.** A bounded codec: discovery and management, and the common
  clusters. Lengths and counts are checked before allocation; strings and lists
  are capped; an unknown cluster, command or attribute is a typed value and gets
  the specified status, never a panic. ZCL data says nothing about who sent it:
  authorisation uses the APS and NWK security report.

## 10. Bounds

Defaults are constructor parameters with hard ceilings (RAD00 section 8).

| Resource | Default |
|---|---|
| frame | 127 bytes |
| MAC: pending confirms / indirect frames / duplicate entries | 8 / 8 / 32 |
| replay windows and ceilings (source, key) | 64 per accepted key generation, at most 2 generations |
| reassembly: 6LoWPAN / APS | 4 x 1,280 bytes secured and 1 unsecured / 4 x 1 KiB |
| neighbors / routes / children | 32 / 64 / 32 |
| MLE parent candidates / commissioning sessions | 8 / 1 |
| broadcast transaction entries | 16 |
| joiner relay sessions | 2, each with a deadline |
| unsecured frames handled per second | 16 |
| events per layer | 32 |

## 11. Fault matrix

Each row is tested for **handling** while the fault lasts and **recovery** after
it clears, on fakes and, where air is involved, RAD01 with a fixed seed. A
scripted fault that never fires fails the test (AIR-F4).

### 11.1 Frame and MAC

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-F1 | truncated, oversize, reserved bits, lying element length | typed drop, counted | next good frame parses |
| M-F2 | loss, collisions, hidden node, interferer, weak signal | backoff, bounded retry, `NoAck` or `ChannelAccessFailure` | air clears: delivery resumes |
| M-F3 | lost, forged or late acknowledgement | identical retransmission; delivered once | next exchange normal |
| M-F4 | duplicate and replayed frames | acknowledged, not delivered | genuine traffic flows |
| M-F5 | association flood; address conflict; lost response | bounded table; `TransactionOverflow` or timeout | honest device associates |
| M-F6 | sleepy child misses polls; wakes late; clock drift at the limit | frame expires; `TransactionExpired` | next frame delivered on poll |
| M-F7 | radio reset, missed completion interrupt, queue overflow | `RadioFault`; epoch ends; nothing resent above | new radio handle, rejoin |
| M-F8 | a forged secured frame with the next sequence number, then the genuine one; frames queued to several destinations, and a broadcast, with one unacknowledged | forgery does not open and leaves the duplicate table alone; one sealed frame outstanding in all, sealed when sent; the broadcast waits unsealed | genuine frame delivered; queue drains in order |
| M-F9 | unsecured data, routing and command frames, also as a flood, as fragments and through a joiner router | parsed only by the NWK parser or 6LoWPAN's unsecured class; delivered only after that layer's own security check or as a listed kind, rate limited; relay only to the commissioner | secured traffic unaffected; an honest joiner joins once the flood stops |
| M-F10 | forged polls for a secured child; `set_pending` table full; unauthenticated association left idle | frames stay queued until acknowledged after an authenticated poll, or expiry; pending set for all; association expires | the real child receives its frame |

### 11.2 Security and persistence

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-S1 | power cut at every counter store step | no counter used twice; block skipped | sends above every earlier value |
| M-S2 | store full, unreadable, corrupt, rolled back | `CounterUnavailable`; nothing secured sent; rollback retires keys where detectable | repair the medium, then as M-S8: a new extended address where allowed, or the operator attests that every key this address sent under is replaced |
| M-S3 | power cut at every replay-ceiling write | a frame accepted before is never accepted again | freshness re-established or sender passes the ceiling |
| M-S4 | forged high counter, then the genuine frame | genuine delivered | |
| M-S5 | wrong key, altered header or payload, weaker level, unsecured frame | not delivered | right frame delivered |
| M-S6 | key rotation in mid-traffic, lost switch message | current and next accepted only | laggard catches up or rejoins |
| M-S7 | entropy failure | no key, challenge or join | healthy source works |
| M-S8 | leave, factory reset, rekey, recommissioning; counter record blank, empty, corrupt or exhausted | the record is untouched by every reset path; lost or exhausted: `CounterUnavailable`, nothing secured sent | a new extended address where allowed, or the operator attests that every key this address sent under is replaced |
| M-S9 | a stale older slot with an unreadable newest slot; a failed scrub; chip erase or reflash | every open raises by one block and reserves by one before use; an erased region reads `Unformatted` and nothing secured is sent | sends above every earlier value; after erase: new address or attestation |
| M-S10 | a captured Zigbee frame from a source never heard; factory reset, then a replay | the first authenticated frame is admitted: until a higher genuine counter is accepted, an attacker may replay every captured frame of that source under that key, in increasing counter order, each once (stated residual); entries survive factory reset, so an admitted replay is refused | genuine later frames delivered |
| M-S11 | ceiling store corrupt, unreadable or unexpectedly blank | nothing secured accepted from any source | re-provisioning, only after attested replacement of every key, key-transport link keys included; a new extended address is not enough |
| M-S12 | ceiling store or table full | a new source is refused; a ceiling that cannot be persisted means no delivery; nothing evicted | room after a key is retired: operator attestation, or the key sequence moving past it |
| M-S13 | three key rotations with no operator | each key passed by is committed as retired before its ceilings are dropped; the table does not fill | the node keeps hearing secured traffic |
| M-S14 | leave or factory reset, then a rejoin that installs the same key; captured frames replayed | the key's check value finds its entries, which are reused; the captured frames are refused | genuine later frames delivered |

### 11.3 6LoWPAN

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-L1 | drop, reorder, duplicate a fragment | reassembled or dropped whole | next datagram arrives |
| M-L2 | overlapping, conflicting or oversize fragment; an unsecured fragment matching a secured datagram | the class's own datagram discarded; the secured one is untouched by unsecured input | |
| M-L3 | first fragments only, from many sources | quota per source; deadline frees | honest sender reassembles |
| M-L4 | unknown context, elided checksum, bad IPHC combination | dropped, counted | |
| M-L5 | unsecured fragment flood | only the unsecured buffer fills | secured datagrams reassemble throughout |
| M-L6 | a datagram that decompresses past its declared size or 1,280; deep extension or nested headers | dropped, counted, before any copy past the bound | the next datagram is delivered |

### 11.4 Thread

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-T1 | every attach message dropped, delayed, replayed | back-off; no half-attached state | attaches |
| M-T2 | parent dies, moves or reboots | detect by deadline; re-attach | new parent |
| M-T3 | router and leader churn | stale entries expire; new leader | routes converge within a stated bound |
| M-T4 | partition, asymmetric link, then merge | each side works; no permanent loop | one partition, one leader |
| M-T5 | reboot of every node at once; power cut during state save | counters and dataset old or new | network re-forms |
| M-T6 | old key sequence, forged advertisement, forged router id | ignored | genuine traffic unaffected |
| M-T7 | commissioning: wrong secret, abort at every step, flood, relay loss | charged attempt, back-off, window closes; no dataset released | right secret joins |
| M-T8 | joined but cannot attach; power cut at commit | previous state restored | retry succeeds |
| M-T9 | the leader is lost, also while another node is rebooting | timeout; one new leader per partition; no permanent loop | the old leader returns and the network converges |
| M-T10 | reboot at every step of a key rotation | the persisted sequence never decreases; current or next accepted | laggard catches up or rejoins |

### 11.5 Zigbee

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-Z1 | lost route request or reply; node on route dies | route error; bounded rediscovery | new route |
| M-Z2 | broadcast storm; table full | dropped, counted; no amplification | traffic resumes |
| M-Z3 | join while closed; well-known key; wrong install code; ZDO permit-join against policy | refused | permitted join with an install code works |
| M-Z4 | power cut during join, key switch or counter save | old or new network state | rejoin works |
| M-Z5 | replayed, altered or unsecured NWK or APS frame | not delivered | |
| M-Z6 | lost APS acknowledgement or fragment | retry then typed failure; no double delivery | next transfer works |
| M-Z7 | hostile ZDO or ZCL lengths, counts, types | typed error or status | next request answered |
| M-Z8 | coordinator absent; partition; sleepy device outlasts its parent entry | stated failure; rejoin with back-off | network restored |
| M-Z9 | Transport-Key, Switch-Key or Remove not APS-secured, under another key or from another address; a repeat of a held key or sequence | ignored; no window or key changed | the trust centre's genuine command works |
| M-Z10 | unsecured trust-centre rejoin by a device without a unique link key | refused | secured rejoin, or an install-code join |
| M-Z11 | an initial Transport-Key not APS-secured under the install-code link key, or one arriving while a network key is held | ignored; no key or window changes | the trust centre's genuine first key is accepted |

## 12. Properties

Each is a test with a `cfg(test)` mutant that must make it fail.

| Id | Property | Mutant it must kill |
|---|---|---|
| MS-P1 | no decoder at any layer panics, over-reads or over-allocates | trusts a length |
| MS-P2 | no limit is exceeded under flood, and no live entry is overwritten | check after insert; least-recently-used eviction |
| MS-P3 | every request gets exactly one confirm, by a deadline | confirm on each retry |
| MS-P4 | a retransmission within one retry cycle is byte-identical; a later attempt is sealed with a new lease and the same sequence number | sealed again within the cycle; old sealed bytes kept after `NoAck` |
| MS-P5 | a frame is delivered at most once | duplicate table ignores source |
| MS-P6 | radio and MAC together do CSMA-CA, acknowledgement and retry exactly once | MAC ignores capabilities |
| MS-P7 | no (key, nonce) covers two byte strings across resets and power cuts | counter persisted after use |
| MS-P8 | a frame accepted once is never accepted again, across resets | ceiling written after delivery |
| MS-P9 | only an authenticated frame advances a replay window | advance before verify |
| MS-P10 | delivered data carries its true security level; below the minimum is never delivered | weakest fragment ignored |
| MS-P11 | an indirect frame goes only to its child, on its poll, before expiry | sent to any poller |
| MS-P12 | a reassembled datagram equals the sent one, or nothing is delivered | accepts overlap |
| MS-P13 | one source cannot exhaust reassembly | shared quota |
| MS-P14 | after faults stop, every node that can reach the network attaches within a stated bound | stuck state after parent loss |
| MS-P15 | after a heal, one leader and one network-data version | equal-weight partitions never merge |
| MS-P16 | no two routers hold one router id in a partition | reuse without delay |
| MS-P17 | forwarding never loops without bound | hop limit not decremented |
| MS-P18 | no dataset or network key is sent to an unauthenticated joiner | sent before confirmation |
| MS-P19 | guesses answered never exceed the limit across reboots | charged after failure |
| MS-P20 | joining is closed unless opened, and closes by its deadline | window never expires |
| MS-P21 | keys and secrets appear in no error, event, trace or `Debug` text | derived `Debug` |
| MS-P22 | the same seed gives the same network trace | iteration over an unordered map |
| MS-P23 | no leave, reset, rekey or recommissioning lowers, erases or recreates the frame counter record | factory reset reprovisions 0 |
| MS-P24 | a frame is sealed when sent; at most one sealed frame is unacknowledged across all destinations until its retry cycle ends, and no broadcast is sealed meanwhile | sealed at enqueue; one outstanding per destination |
| MS-P25 | a secured frame enters the duplicate table only after it opens | inserted before the open |
| MS-P26 | a MAC-unsecured frame is delivered only after the upper layer's own security check or as a listed kind, never otherwise to routing or application | unsecured frame routed |
| MS-P27 | unsecured input cannot touch, discard or exhaust secured reassembly buffers | one shared buffer pool |
| MS-P28 | key and removal commands act only when APS-secured under the trust-centre link key from its address, and a held key changes nothing | NWK security alone accepted; repeated key resets the window |
| MS-P29 | no network key is delivered under a well-known or shared link key | well-known key used for an unsecured rejoin |
| MS-P30 | the key sequence is persisted before use, never decreases and advances only on an authenticated trigger after the guard time | used before persisted; unauthenticated frame advances it |
| MS-P31 | a forged poll removes no frame held for a secured child; a full pending table sets pending for all | dequeue on any poll; new child left unset |
| MS-P32 | a key handle of one purpose cannot seal or open for another | one handle type for all purposes |
| MS-P33 | after leader loss the remaining connected nodes have one leader within a stated bound | no new election after timeout |
| MS-P34 | every open raises the counter record by one block before use, whatever it reports | the raise skipped on a clean report |
| MS-P35 | Zigbee replay entries last as long as their key is accepted, across factory reset; they are dropped only after the retirement is committed, and a retired key on the list is never installed again | entries cleared by factory reset; dropped before the commit; an old Transport-Key reinstalls a retired key |
| MS-P36 | a corrupt, unreadable or unexpectedly blank ceiling store accepts nothing secured | read as no ceilings |
| MS-P37 | the initial Transport-Key is accepted only under the install-code link key and only while no network key is held | accepted again while a key is held |
| MS-P38 | a source with no entry is delivered nothing until its admission write has committed, and a retired key is never admitted | the replay check accepts an absent source with ceiling zero; delivered before the commit; reinstall gets a fresh generation |

Exhaustive or proof candidates: frame addressing combinations, fragment offset
arithmetic, counter block arithmetic. Fuzz every decoder and byte-decoded
operation sequences per layer. Multi-node runs use fixed seed sets and record
convergence times; they are evidence about those runs only.

## 13. Interoperability and differential oracle (#23419)

A test that only talks to itself can agree on a wrong reading. Each layer needs
something independent.

Everything the table says about an implementation, its features or its licence is
from memory: to verify (V9, V10, V20), and the standard's own vectors (V3, V12,
V14, V16) are what a brick is accepted against.

| Layer | Oracle | To establish first |
|---|---|---|
| frame | a packet analyser's dissectors over traces exported from RAD01 | export format; which fields it checks |
| MAC and security | published example frames (the crate's vector tests); OpenThread's MAC | vector provenance (V3) |
| 6LoWPAN | OpenThread; dissectors; a second independent implementation | licences of candidates |
| MLE, mesh, commissioning | OpenThread (BSD-3) simulation nodes on the same air, both as parent and child, leader and router | how to bridge its simulation radio to RAD01, and whether it can run on virtual time (V9) |
| Zigbee | dissectors; recorded captures from real devices; an open implementation if one with a usable licence exists | survey and licences (V10) |

Rules: the oracle is a separate process or dev-only program, never linked into a
product; runs are local or in the package BUILD, with no new per-PR workflow; its
version is pinned and recorded; a run that compared zero exchanges fails; every
masked field is listed; captures are reviewed for keys and addresses before
committing. Runs against an external process may not be deterministic and are
labelled so. Passing is not certification.

## 14. To verify before code relies on it

| Id | Item | Source to check |
|---|---|---|
| V1 | CSMA-CA constants, retry limits, timing units, turnaround, acknowledgement wait | IEEE 802.15.4 |
| V2 | 2015 frame addressing and PAN compression rules, information element formats | IEEE 802.15.4 |
| V3 | CCM* nonce layouts and example frames, per standard, checked separately | IEEE 802.15.4 annex; Zigbee specification |
| V4 | MLE security layout and key derivation; transport port | Thread specification |
| V5 | version comparison, advertisement and leader timeouts, router id reuse delay | Thread specification |
| V6 | partition merge ordering and weighting | Thread specification |
| V7 | commissioning handshake profile | Thread specification; EC J-PAKE and DTLS documents |
| V8 | joiner secret alphabet, length and check rules | Thread specification |
| V9 | OpenThread simulation interfaces and time control | OpenThread documentation |
| V10 | Zigbee tables, timers, status codes, trust-centre procedures | Zigbee specification |
| V11 | fragmentation and compression rules, reassembly time limit | RFC 4944, RFC 6282 and their updates |
| V12 | MLE nonce construction and associated data | Thread specification and its vectors |
| V13 | how the extended address is derived from the IPv6 interface identifier | Thread specification; RFC 4944 |
| V14 | Thread key derivation and key index | Thread specification and vectors |
| V15 | key switch guard time; whether the previous key sequence is accepted | Thread specification |
| V16 | Zigbee hashes, key derivations and install-code CRC | Zigbee specification and vectors |
| V17 | APS frames secured without an extended nonce | Zigbee specification |
| V18 | the joiner key-encryption step that delivers the network key | Thread specification |
| V19 | 2015 enhanced acknowledgements | IEEE 802.15.4 |
| V20 | the licence of any reference implementation, before any use | the implementation's licence text |
| V21 | every statement in sections 5 to 9 about what a standard does: unsecured frame kinds, trust-centre commands and protection, Zigbee's lack of a freshness handshake, polls, commissioner role | the standard's text and vectors |
| V22 | whether a peer restarts its outgoing frame counter on key rotation | Thread specification; Zigbee specification |

**Access and terms.** The RFCs are public. The terms for obtaining and using the
IEEE, Thread and Zigbee documents are to be confirmed by the owner before the
dependent bricks start; nothing from them is copied into the repository.
Certification and use of the protocol names are out of scope and are not claimed.

## 15. Bricks, ports, capabilities, order

| Order | Issue | Brick | Takes | Sections | `required_capabilities` |
|---|---|---|---|---|---|
| 1 | [#23408](https://github.com/adhithyan15/coding-adventures/issues/23408) | frame codec | bytes | 4 | `[]` |
| 2 | [#23409](https://github.com/adhithyan15/coding-adventures/issues/23409) | MAC | `Ieee802154RadioPort`, counter service, `ReplayCeilingStore`, keys, clock, entropy | 5, 6 | `[]` |
| 3 | [#23410](https://github.com/adhithyan15/coding-adventures/issues/23410) | 6LoWPAN | `MacData`, clock | 7 | `[]` |
| 4 | [#23411](https://github.com/adhithyan15/coding-adventures/issues/23411) | MLE | `MacManagement`, datagram port (from the IPv6/UDP brick), counter service, `ReplayCeilingStore`, keys, store | 8.1 | `[]` |
| 5 | [#23412](https://github.com/adhithyan15/coding-adventures/issues/23412) | mesh | MLE, the datagram port, store | 8.2 | `[]` |
| 6 | [#23413](https://github.com/adhithyan15/coding-adventures/issues/23413) | commissioning | datagram port, DTLS port, crypto bricks, store | 8.3 | `[]` |
| 4 | [#23414](https://github.com/adhithyan15/coding-adventures/issues/23414) | NWK and APS | `MacData`, `MacManagement`, keys, counter service, `ReplayCeilingStore`, store | 9 | `[]` |
| 5 | [#23415](https://github.com/adhithyan15/coding-adventures/issues/23415) | ZDO and ZCL | APS data service | 9 | `[]` |
| any | [#23416](https://github.com/adhithyan15/coding-adventures/issues/23416), [#23417](https://github.com/adhithyan15/coding-adventures/issues/23417) | radio drivers | implement `Ieee802154RadioPort` | RAD02 | the one radio peripheral |
| last | [#23418](https://github.com/adhithyan15/coding-adventures/issues/23418) | firmware images | composition only | all | union of its adapters: radio, flash regions, clock, `rand:read` |
| with 4 | [#23419](https://github.com/adhithyan15/coding-adventures/issues/23419) | oracle | RAD01 trace and bridge | 13 | dev-only; process and loopback network for the oracle only |

One injected counter service is shared by all layers; `ReplayCeilingStore` is a
named port. No layer makes its own counter or ceiling store. Both are taken by
the MAC, MLE, and NWK and APS bricks.

Crypto from RAD00 section 6.3: AES-CCM for the MAC; AES-MMO, and HMAC over it,
for Zigbee; HMAC-SHA-256 for Thread key derivation; P-256, EC J-PAKE and DTLS
for commissioning (with PBKDF2 and AES-CMAC where RAD00 section 6.1 lists
them). Which primitive each standard uses is to verify (V14, V16, V21).

**From RAD02 §5.1:** `set_pending`, `set_pending_all`, `TooLarge`, all set in a
new epoch, and `acked_pending` (section 5.3).

## 16. Left out of v1, and open questions

Left out, each `Unsupported`: beacon-enabled mode and guaranteed time slots,
TSCH, scheduled low-power listening, border router, multicast forwarding beyond
what attach needs, Green Power, touchlink, dynamic link keys, over-the-air
update, running Thread and Zigbee at once, certification.

| Question | Default until decided |
|---|---|
| Thread or Zigbee first after the MAC | Thread, because an open oracle exists |
| which specification revisions | pinned in each brick's first change, after access is confirmed |
| do D25 and D27 change | their layer names stand; this file governs ports, bounds and security |
| frame counter block size on real flash | 1,024, revisited with measured endurance |

## 17. Open decisions for the owner

Each default is what the spec does until the owner decides otherwise.

| # | Decision | Default taken | Trade-off |
|---|---|---|---|
| 1 | the frame counter record is lost | send nothing secured until every key this address sent under is replaced, or take a new extended address where Thread allows one (to verify, V21) | a device can need an operator; guessing a counter would reuse a nonce |
| 2 | the Zigbee replay table is full | refuse new peers; no forced rekey | a large network needs a larger table; a network that churns devices will eventually refuse new peers until keys are replaced; forced rekey would disturb every device |
| 3 | the well-known link key | not allowed in v1; if allowed later, opt-in per join window and reported as an event | devices without install codes cannot join |
| 4 | who owns IPv6 and UDP | a separate brick, coordinated with the TCP/IP stack under review (#22797); the mesh defines only a narrow datagram port | the Thread bricks wait for that port |
| 5 | access to the standards' text | required before the MLE and Zigbee security bricks start; those issues are blocked until then | delays them; building from memory would only agree with itself |
| 6 | sealed frames in flight | at most one unacknowledged across all destinations, held for one retry cycle | counters leave in order; a silent destination delays secured sends for a retry cycle; a lost acknowledgement then a reseal can deliver twice once the duplicate entry has gone |
| 7 | the counter region can stop for good | it stays stopped: recovery only by a new extended address or attested key replacement (RAD02 6.4.11) | stopping is safe for a nonce, but a deployed device then needs an operator |

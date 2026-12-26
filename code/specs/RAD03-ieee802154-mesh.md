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
relies on them are not stated from memory; they are listed in section 14.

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
   sixlowpan    (IPv6 compression, fragments)           zigbee-nwk   (+ NWK security, routing)
      \                                                   /
       +------------------- MacService -------------------+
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
pub enum MacRequest<'a> {
    Data { handle: u8, to: MacAddress, payload: &'a [u8], security: SecurityRequest,
           ack: bool, indirect: bool },
    Scan { kind: ScanKind, channels: ChannelMask },          // energy, active
    Associate { coordinator: MacAddress, capability: u8 },
    AssociateResponse { device: u64, short: u16, status: AssociationStatus },
    Disassociate { device: MacAddress },
    Poll { parent: MacAddress },
    Purge { handle: u8 },
    Start { pan: u16, channel: u8, short: u16 },
}
pub enum MacEvent<'a> {
    Confirm { handle: u8, status: MacStatus },   // exactly one per accepted request
    Data { from: MacAddress, to: MacAddress, payload: &'a [u8],
           security: LinkSecurity, rssi: i8, quality: u8 },
    Beacon { .. }, AssociationRequest { .. }, PollReceived { .. },
}
pub enum MacStatus { Success, NoAck, ChannelAccessFailure, TransactionExpired,
                     TransactionOverflow, NoData, SecurityFailed, CounterUnavailable,
                     Purged, RadioFault, Cancelled }
```

Thread and Zigbee see only this.

### 5.2 Channel access, acknowledgement, retry

- Unslotted CSMA-CA: a random number of backoff periods, a clear-channel check,
  a growing exponent, a bounded number of attempts. Randomness is injected;
  constants are item V1.
- An acknowledgement is matched on sequence number (and address where the frame
  version carries one). No match by the deadline: retransmit the **identical**
  secured bytes (RAD-I12) up to a bounded count, then `NoAck`.
- The capability record of the radio port says whether hardware does CSMA-CA,
  acknowledgements or retries. The MAC does exactly what the hardware does not.
- Duplicate suppression: the last sequence number per source, at most 32
  sources, expiring. A duplicate is acknowledged and not delivered.
- Acknowledgements are unauthenticated: `Success` means a radio answered, not
  that a layer above acted. A forged acknowledgement can hide a loss; layers
  that need certainty acknowledge end to end.

### 5.3 Association and indirect transmission

- Scan results are bounded (32 networks). Association is a request, a poll and a
  response, each with a deadline. A coordinator accepts at most 4 pending
  associations; address allocation never gives one address to two devices.
- Association frames are unauthenticated in the base MAC. Nothing they grant is
  trusted until the network layer above authenticates the device.
- A parent holds frames for a sleeping child: at most 8 per parent and 2 per
  child, each expiring. It sets "frame pending" in the acknowledgement to that
  child's poll and sends one frame per poll.
- **A needed port addition.** Where hardware sends the acknowledgement, the MAC
  cannot set "frame pending" in time. `Ieee802154RadioPort` needs
  `set_pending(address, bool)` over a bounded table, with a capability bit; a
  radio without it either sets the bit for every poll or does not serve sleepy
  children. RAD02 must be amended (section 15).

### 5.4 Security

| Step | Rule |
|---|---|
| send | `counters.reserve_next(extended address)` gives a **lease**; the lease is consumed by `seal_frame` (or `seal_zigbee`); no lease, no frame: `CounterUnavailable` |
| retry | the sealed bytes are kept and resent; never sealed again |
| receive | only for a known neighbor with a key: `IncomingReplayGuard::open_frame(bytes, key, minimum_level)` |
| ceiling | before delivering a frame above the stored ceiling for its (source, key), persist a new ceiling `counter + block` (RAD-I9); if that fails, do not deliver |
| boot | `restore` each stored ceiling before receiving |

- The guard only advances after authentication (RAD-I2). Its table is unbounded
  in itself, so the MAC admits a new source only if its own neighbor table has
  room, and never evicts an entry to make room (RAD-I10).
- After a reboot, genuine frames at or below the ceiling are refused until the
  sender passes it, or until freshness is re-established by the layer above
  (MLE challenge and response; Zigbee rejoin), which may then lower nothing but
  may start a new window under a new key.
- The minimum level has no default. Levels without integrity are refused where
  security is required. Application data is never accepted unsecured.
- A replaced key: the old window is forgotten only once the old key is no longer
  accepted.

### 5.5 The counter store

`FrameCounterStore` (`load`, `compare_and_store`) is implemented over RAD02's
`TwoSlot`. One counter per source address is shared by **all** keys and layers
(MAC, MLE, Zigbee NWK and APS), which is safe because it only rises. The pair is
formatted and the record provisioned only when fresh keys are installed; a
missing or corrupt record is never taken as zero. Exhausting the 32-bit space
stops secured sending until the device is wiped and given new keys. The block
size trades flash wear against values skipped per reset (default 1,024).

## 6. What `ieee802154-security` still lacks for this stack

The lease API is used as it is. These are gaps to be closed **in that crate**
(never by taking raw CCM* from `hazmat` in a protocol brick):

| Id | Gap | Needed by |
|---|---|---|
| S1 | `seal_frame` always writes an extended source address; a mesh that sends short source addresses needs the extended address to stay in the nonce and leave the header | MAC, Thread |
| S2 | `open_frame` takes the source from the frame; it needs the caller's extended address for short-addressed frames | MAC, Thread |
| S3 | no send or receive path for MLE's security layout | Thread MLE |
| S4 | `seal_zigbee` has no matching open with replay protection | Zigbee NWK and APS |
| S5 | 2015 frames with information elements and encrypted command frames are refused | Thread features using them |
| S6 | the crate is `std` | bare metal |

Until S1 and S2 exist, no claim of interoperating with another Thread
implementation can be made. Until the branch merges, nothing secured is built.

## 7. 6LoWPAN

`MeshDatagram` is its upward interface: send and receive whole IPv6 datagrams of
up to **1,280 bytes** between link addresses.

- IPHC and UDP header compression (RFC 6282) and fragmentation (RFC 4944).
  Compression contexts come from the network layer; an unknown context id drops
  the datagram. An elided UDP checksum is refused.
- Reassembly is keyed by (source, destination, size, tag). At most 4 buffers of
  1,280 bytes, 1 per source; a source at its quota cannot take another's.
- A declared size above 1,280 or a fragment outside it drops the datagram.
  Overlapping or conflicting fragments discard the whole datagram; an identical
  duplicate is ignored. Non-final fragments must be multiples of 8 bytes.
- A buffer is freed at its deadline (default 5 s, never above the RFC's limit),
  counted from the first fragment and not extended by later ones.
- A fragmented datagram mixes no security levels: the delivered level is the
  weakest of its fragments, and a secured datagram rejects an unsecured fragment.
- Mesh-under forwarding and fragment forwarding are not used in v1.

## 8. Thread

### 8.1 MLE and attach

Device roles: detached, sleepy end device, end device, router-eligible end
device, router, leader. Attach: parent request, parent responses (bounded to 8
candidates), child id request, child id response, each with challenge and
response where the specification requires it. Parent choice is deterministic for
the same inputs. A lost parent leads to re-attach with exponential back-off and
jitter, never a tight loop. MLE is secured with keys derived from the network
key and key sequence (V4); only the current and next sequence are accepted.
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
physical action opens; **an attempt is charged, durably, before sending anything
that lets the peer test a guess**; persisted back-off; one session at a time;
credentials take effect only after the device has attached, and the old state is
restored if it does not. The PRV00 QR payload is reused only if it can carry a
conforming secret (#23393, #23413 decide after V8). PRV00 itself may instead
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
  seconds (RAD-F13). Install-code link keys are preferred; the well-known default
  link key is refused unless the caller's policy names it (RAD-F14). Touchlink is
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
| replay entries (source, key) | 64 |
| reassembly: 6LoWPAN / APS | 4 x 1,280 bytes / 4 x 1 KiB |
| neighbors / routes / children | 32 / 64 / 32 |
| MLE parent candidates / commissioning sessions | 8 / 1 |
| broadcast transaction entries | 16 |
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

### 11.2 Security and persistence

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-S1 | power cut at every counter store step | no counter used twice; block skipped | sends above every earlier value |
| M-S2 | store full, unreadable, corrupt, rolled back | `CounterUnavailable`; nothing secured sent; rollback retires keys where detectable | repair or new keys |
| M-S3 | power cut at every replay-ceiling write | a frame accepted before is never accepted again | freshness re-established or sender passes the ceiling |
| M-S4 | forged high counter, then the genuine frame | genuine delivered | |
| M-S5 | wrong key, altered header or payload, weaker level, unsecured frame | not delivered | right frame delivered |
| M-S6 | key rotation in mid-traffic, lost switch message | current and next accepted only | laggard catches up or rejoins |
| M-S7 | entropy failure | no key, challenge or join | healthy source works |

### 11.3 6LoWPAN

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-L1 | drop, reorder, duplicate a fragment | reassembled or dropped whole | next datagram arrives |
| M-L2 | overlapping, conflicting, oversize, unsecured fragment | datagram discarded | |
| M-L3 | first fragments only, from many sources | quota per source; deadline frees | honest sender reassembles |
| M-L4 | unknown context, elided checksum, bad IPHC combination | dropped, counted | |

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

### 11.5 Zigbee

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| M-Z1 | lost route request or reply; node on route dies | route error; bounded rediscovery | new route |
| M-Z2 | broadcast storm; table full | dropped, counted; no amplification | traffic resumes |
| M-Z3 | join while closed; default key without policy; wrong install code | refused | permitted join works |
| M-Z4 | power cut during join, key switch or counter save | old or new network state | rejoin works |
| M-Z5 | replayed, altered or unsecured NWK or APS frame | not delivered | |
| M-Z6 | lost APS acknowledgement or fragment | retry then typed failure; no double delivery | next transfer works |
| M-Z7 | hostile ZDO or ZCL lengths, counts, types | typed error or status | next request answered |
| M-Z8 | coordinator absent; partition; sleepy device outlasts its parent entry | stated failure; rejoin with back-off | network restored |

## 12. Properties

Each is a test with a `cfg(test)` mutant that must make it fail.

| Id | Property | Mutant it must kill |
|---|---|---|
| MS-P1 | no decoder at any layer panics, over-reads or over-allocates | trusts a length |
| MS-P2 | no limit is exceeded under flood, and no live entry is overwritten | check after insert; least-recently-used eviction |
| MS-P3 | every request gets exactly one confirm, by a deadline | confirm on each retry |
| MS-P4 | a retransmission is byte-identical | sealed again |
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

Exhaustive or proof candidates: frame addressing combinations, fragment offset
arithmetic, counter block arithmetic. Fuzz every decoder and byte-decoded
operation sequences per layer. Multi-node runs use fixed seed sets and record
convergence times; they are evidence about those runs only.

## 13. Interoperability and differential oracle (#23419)

A test that only talks to itself can agree on a wrong reading. Each layer needs
something independent.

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

**Access and terms.** The RFCs are public. The terms for obtaining and using the
IEEE, Thread and Zigbee documents are to be confirmed by the owner before the
dependent bricks start; nothing from them is copied into the repository.
Certification and use of the protocol names are out of scope and are not claimed.

## 15. Bricks, ports, capabilities, order

| Order | Issue | Brick | Takes | Sections | `required_capabilities` |
|---|---|---|---|---|---|
| 1 | [#23408](https://github.com/adhithyan15/coding-adventures/issues/23408) | frame codec | bytes | 4 | `[]` |
| 2 | [#23409](https://github.com/adhithyan15/coding-adventures/issues/23409) | MAC | `Ieee802154RadioPort`, `FrameCounterStore`, keys, clock, entropy | 5, 6 | `[]` |
| 3 | [#23410](https://github.com/adhithyan15/coding-adventures/issues/23410) | 6LoWPAN | `MacService`, clock | 7 | `[]` |
| 4 | [#23411](https://github.com/adhithyan15/coding-adventures/issues/23411) | MLE | `MacService`, `MeshDatagram`, keys, store | 8.1 | `[]` |
| 5 | [#23412](https://github.com/adhithyan15/coding-adventures/issues/23412) | mesh | MLE, `MeshDatagram`, store | 8.2 | `[]` |
| 6 | [#23413](https://github.com/adhithyan15/coding-adventures/issues/23413) | commissioning | UDP `PacketLink`, DTLS port, crypto bricks, store | 8.3 | `[]` |
| 4 | [#23414](https://github.com/adhithyan15/coding-adventures/issues/23414) | NWK and APS | `MacService`, keys, counter store, store | 9 | `[]` |
| 5 | [#23415](https://github.com/adhithyan15/coding-adventures/issues/23415) | ZDO and ZCL | APS data service | 9 | `[]` |
| any | [#23416](https://github.com/adhithyan15/coding-adventures/issues/23416), [#23417](https://github.com/adhithyan15/coding-adventures/issues/23417) | radio drivers | implement `Ieee802154RadioPort` | RAD02 | the one radio peripheral |
| last | [#23418](https://github.com/adhithyan15/coding-adventures/issues/23418) | firmware images | composition only | all | union of its adapters: radio, flash regions, clock, `rand:read` |
| with 4 | [#23419](https://github.com/adhithyan15/coding-adventures/issues/23419) | oracle | RAD01 trace and bridge | 13 | dev-only; process and loopback network for the oracle only |

Crypto from RAD00 section 6.3: AES-CCM for the MAC, AES-MMO for Zigbee, P-256
and EC J-PAKE for commissioning.

**Amendment RAD02 needs:** `set_pending` on `Ieee802154RadioPort` with a
capability bit (section 5.3).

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

# DIO10 — Encryption at rest on the edge box

| Field | Value |
|---|---|
| Subject | keeping what is on the box's storage card useless to someone who takes the box or the card |
| Parent | [PRN00](PRN00-composable-print-stack.md). Builds on [DQ00](DQ00-record-log.md), [IDM00](IDM00-idempotency-store.md), [DQ02](DQ02-durable-queue.md), DIO08, PRN16, PRN28, [VER00 §8](VER00-verified-shipping-program.md), [VER15](VER15-weakness-registry.md), [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md) |
| Crates | `sealed-records` (the layer), `key-provider` (the seam and its fakes) |
| Status | **Specification only. No code, no server, no unlock protocol exists.** Data on a box built today is in cleartext |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Requirement

Data on the edge box's disk stays encrypted. Someone who gets the box, or its
storage card, must not be able to make use of the data.

Encryption alone does not meet it. A cipher whose key sits on the same card is a
locked box with the key taped to the lid. **Where the key lives decides whether
this requirement is met**; the rest of this document is bookkeeping around that
one choice.

Boot unlock, described here, opens the stores without a person. An application may add its own approval or release step above this layer. Rotation cadence and unlock mode are deployment settings.

## What is and is not defended

| Attacker | With the recommended default (network-bound share plus server share; until built, site-admin approval) |
|---|---|
| copies or takes the storage card | ciphertext and no key **by itself**. The copy holds the device key, so it can **ask** for the roots: away from the site network it gets nothing. On that network, or under approval: see the lease check and fingerprint in the unlock protocol; a clone there can unlock if the real box stays off past its lease |
| takes the whole box, powered off | defended **provided** it is kept off the site network, nobody approves its unlock and it is revoked |
| alters records on the card without the key | detected: authentication fails, nothing is used |
| puts back an older, genuine card image | **not detected by the box.** Needs the server check or a hardware counter |
| takes the box while it is running | **not defended**: keys and plaintext are in memory |
| steals a powered box with its own uplink (LTE, battery) | **not defended**: it stays unlocked until revoked, unless a lock-on-change option is on |
| alters the software on the card, returns it, and waits for an unlock | **not defended** without secure boot |
| holds the printed labels or the printer | out of scope: paper is readable |

The box's encryption has nothing to do with the authenticity of what it prints. A box holds no content-signing key with or without it.

## What is on the card

| Data | Where | Protection | Keep it until |
|---|---|---|---|
| job queue: payloads, label documents up to 64 KiB, keys, history | DQ02 log | sealed | item terminal, then compaction |
| idempotency keys and outcomes | IDM00 log, or inside the queue log | sealed | retention (IDM00) |
| effect journal, intent copy, sync cursors | DIO08 logs | sealed | acknowledged plus the retention window |
| lifecycle events | DQ04 log | sealed | acknowledged by the server |
| larger label documents | blob files | sealed | the item that names them is terminal |
| rasters and printer byte streams | **memory only, never written** | — | the job ends |
| local API tokens, client pairing keys (PRN25) | secrets file | sealed; tokens stored as digests where possible | revoked |
| trust bundle, issuer public keys | file | public data, root-signed; not sealed (its sequence floor is, below) | replaced |
| **state log**: secrets-file version and digest, trust-bundle sequence floor, server-time floor, trust-anchor hash | log | sealed and chained | never; compacted |
| **device identity key**, heartbeat key (DIO08) | files | **cleartext**, needed to ask for the unlock | revoked |
| **server pin, root public key, server address** | file | cleartext, not secret; a card writer can change them, and the unlock exchange detects it (below) | replaced |
| **network credentials** (Wi-Fi, LTE) | OS configuration | **cleartext**, needed to reach the server | changed |
| boot counter | file | cleartext | — |
| logs | memory only by default (volatile journal) | scrubbed | reboot |

The three rows marked cleartext are what a thief reads. The device key lets the
thief **ask** as this box until revoked. The network credential lets the thief
join that network, so boxes belong on their own network or VLAN with access to
the server only, and the credential is changed after a theft.

### Keep as little as possible

Encryption protects data; deleting it protects it better.

1. No personal data on the box. Intent and job formats carry no field for it; a
   person is named by an opaque id.
2. Application data only inside the documents and payloads of queued jobs. No copy of the application's records and no history of them.
3. A printed payload goes as soon as its item is terminal and, for blobs, at
   once. An item `AwaitingConfirmation` or `InDoubt` keeps its payload, because
   a person may order a retry. Terminal history (`meta`) holds ids and reasons,
   never label text.
4. The queue compacts after a bounded number of terminal items or a bounded
   time (defaults: 50 items, 1 hour), so dead payloads leave the log.
5. Logs hold ids, sizes, states and error kinds. Never payloads, label text,
   business data, keys, tokens, pairing codes or printer serials.

Deleting on SD cards and flash is not erasure: wear levelling may keep old
blocks. Old ciphertext remains readable to anyone who later obtains its key.
Retiring a key (rotation, below) is the only erasure this design claims.

## Where the layer goes

```text
 durable-queue   idempotency-store   edge-sync journal   durable-lifecycle
        └──────────────┬──────────────────┴─────────────────┘
                       │ RecordSource / RecordStore      (record-log's seam)
              SealedSource / SealedStore   <- KeyProvider, Random   (sealed-records)
                       │ RecordSource / RecordStore      (ciphertext)
                    Log<M>  ->  LogMedium  ->  files on the card
```

**Records, not bytes.** An `EncryptedMedium` under `LogMedium` was considered
and rejected: the log reads arbitrary ranges, so it could not use an
authenticated cipher; a position-keyed stream cipher would reuse keystream when
a segment is erased or a torn tail is replaced; and erased-space detection would
break. At the record seam each record is one authenticated message, and the
queue and the stores (which already open over any `RecordSource`) do not
change. The log format, its CRC and its crash rules are unchanged; its CRC now
covers ciphertext.

Still visible on the card: record count, order, sizes, log sequence numbers and
which writes were snapshots. Padding is not specified.

Operating-system disk encryption (`dm-crypt`) would also cover configuration and
network credentials. It can be added underneath; it has the same key placement
problem, its common modes do not authenticate, and it cannot be tested with our
fakes. It is not part of this specification.

### Interfaces

```rust
pub struct KeyGeneration(pub u32);
pub struct RootKey(Zeroizing<[u8; 32]>);          // no Clone, Debug, Display or serialisation
pub struct KeyRing { pub current: KeyGeneration, /* current plus not yet retired roots */ }
pub enum KeyError { Locked, Unreachable, AwaitingApproval, Revoked, Denied, Corrupt, Hardware }

pub trait KeyProvider {
    fn unlock(&mut self) -> Result<KeyRing, KeyError>;
}
pub trait Random { fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomError>; }

pub struct SealedSource<R: RecordSource> { pub inner: R, pub keys: StoreKeys, pub random: Box<dyn Random> }
pub enum SealError<E> {
    Store(E),
    Unauthentic { record: u64 },      // tag failed
    OutOfChain { record: u64 },       // wrong sequence or predecessor
    MissingKey(KeyGeneration),
    Format,                           // unknown version, short envelope
    Random,
}
```

`SealedSource` implements `RecordSource` with
`Error = SealError<R::Error>`; `SealError` travels in `LogError::Medium`.
`StoreKeys` are derived from the ring for **one** named store: a store never
sees the root (least authority). `limits().max_record` is the inner limit minus
the envelope (54 bytes), and `free_bytes` is reported conservatively. A test
must show the queue's capacity arithmetic still leaves compaction room with the
overhead; if it does not, `SealedSource` reports a smaller geometry.

## Cryptography

XChaCha20-Poly1305, HKDF-SHA256 and HMAC-SHA256 from the repository
(`chacha20-poly1305`, `hkdf`, `hmac`, `sha256`, `zeroize`, `ct-compare`). AES
is **not** used: the repository's `aes` is table-driven, which leaks through the
cache.

### Key hierarchy

```text
 root key (32 bytes, one per box, one per generation; from KeyProvider)
   ├─ HKDF(salt = device id, info = "CA-EAR-v1" | "record-enc"   | purpose | store name | generation)
   │       = K_enc    (XChaCha20-Poly1305)
   └─ HKDF(salt = device id, info = "CA-EAR-v1" | "record-nonce" | purpose | store name | generation)
           = K_nonce  (HMAC, for nonces only)
 purposes: journal, queue, idempotency, lifecycle, blobs, secrets
```

Each info field is length-prefixed, so two different inputs never encode alike.
A root is **never derivable from the card alone**: under network-bound unlock it
is `HKDF(server share | network share)`, otherwise the server's random bytes. A
new generation has a fresh random server share, not a derivation from the old.

### Envelope

```text
 version u8 | flags u8 | generation u32 | seq u64 | nonce[24] | ciphertext | tag[16]

 AAD = "CA-EAR-v1" | device id | store name | entry kind (record, snapshot part,
       snapshot trailer) | version | flags | generation | seq | previous tag
```

`previous tag` is the tag of the record before this one in the logical stream
(zero for the very first). It is not stored; the reader knows it.

### Nonces that never repeat

A repeated (key, nonce) pair under ChaCha20-Poly1305 reveals the XOR of two
plaintexts and allows forgery. The obvious counters all fail here:

| Nonce source | Why it repeats |
|---|---|
| log sequence number or position | a torn, never-acknowledged record is discarded and its number is used again |
| counter saved on the card | lost in a crash, or rewound with an old image |
| random alone | correct only while the random source is; early boot and cloned images are where it fails |

So the nonce is **hedged**:

```text
 session  = 16 random bytes, drawn at each open, never stored
 counter  = u64 in memory, +1 for every seal in this session
 nonce    = HMAC-SHA256(K_nonce, session | counter | len(AAD) | AAD | plaintext)[0..24]
```

The nonce is stored in the envelope, so reading needs no state. This is belt
and braces: a 192-bit random XChaCha nonce alone is enough while the random
source works; the synthetic part covers the case where it does not, at the cost
of one HMAC per seal. Why this is safe:

* **Crash mid-write, reboot.** Nothing has to be recovered. The next session
  draws new bytes, and the retried record usually differs anyway.
* **Old image restored, box cloned.** Same: there is no persisted counter to
  rewind.
* **Compaction.** Every record is sealed again with a new nonce. Ciphertext is
  never moved and re-used under new AAD.
* **Broken random source** (the same `session` twice). Two nonces are equal only
  if session, counter, AAD **and** plaintext are all equal, and then the two
  ciphertexts are identical: an observer learns that two writes were the same,
  and nothing else. (Ignoring a 192-bit HMAC collision.)

A failing `Random` still refuses the seal (`SealError::Random`): a broken source
is a fault to report, not to lean on.

### Order, splicing and truncation

The layer keeps `seq`, rising by one per sealed record and continuing across
compactions, and chains tags. On replay:

* the tag must verify under the AAD built from the **expected** predecessor;
* `seq` must be the previous one plus one;
* a log with no snapshot starts at `seq` 0; a snapshot starts at any `seq` and
  **must** end with its sealed trailer (below);
* `read(at)` must return the record whose tag was recorded for that position at
  replay or append, so two genuine records cannot be swapped under an open log.

`record-log` writes its own empty `SNAP_END`, which the layer cannot seal. So
when the inner `SnapshotSource` is exhausted, the layer emits one more sealed
part, the **trailer** (number of parts, first `seq`), and hides it from replay
and from `placed`. A snapshot with a part removed has no valid trailer.

The binding is to device, store (log id), `seq` and predecessor, not to segment
and offset: a `RecordStore` does not know a position before `append`, and
compaction moves records. The chain is the stronger rule for order.

**Detected:** a changed byte, a record from another store or box, reordering,
duplication, removal from the middle or the start.

**Not detected, stated plainly:** removal of records from the **end**, and
replacement of the whole store (or card) by an older genuine copy. Both look
like a box that has not written yet. Only something outside the card can tell:

* **server check (planned):** after unlock the box's journal head and digest are
  compared by DIO08 cursors. A head behind
  what the server has seen means an old image: lanes held. It sees only what had
  been reported before the rollback.
* **hardware monotonic counter (not specified in detail):** needs hardware and
  secure boot to mean anything.

### Failure is closed

Any `SealError` during replay means **no store**: state built by the visitor
before the error is dropped, nothing prints, and the box reports a diagnostic
state. The layer never skips a bad record, never starts an empty store in place
of one it cannot read, never calls `open_salvage`, and never erases because of a
key error. Salvage stays an explicit act of a person; the kept prefix is a valid
chain, so the sealed store opens it.

### Blobs and small files

A blob or secrets file is one envelope, with AAD naming the device, purpose,
file name and, for label documents, the content hash from the queue item. The
chain fields are zero. Writes are temporary file, sync, rename, sync directory.
A swapped or renamed blob fails to open.

### Versions and floors

A sealed file alone can be swapped for an older genuine copy of itself, and an
old trust bundle is still root-signed. Either would bring back a revoked token
or key. So the current secrets-file version and digest, the trust-bundle
sequence floor and the other floors are records in the chained **state log**.
An older secrets file or a bundle below the floor is refused.

Truncating the state log's tail is not detected by the chain. So **every
journal record also carries the head `(seq, tag)` of every sealed store**
(state, queue, idempotency, lifecycle). A store found behind its journalled
head at open is a rollback: fail closed. Rolling back everything together is
left to the server check, which therefore covers all stores; the unlock reply
also carries the server's floors, and the higher value wins.

### Rotation and re-encryption

1. The provider hands over a ring with a new `current` generation and the old
   one.
2. New records use the new generation at once. Old records open with the old.
3. Each store is compacted; compaction seals everything under `current`. Blobs
   and secrets files are rewritten one at a time.
4. When no record or file names the old generation, the box reports that, and
   only then does the key holder destroy it.

A crash at any step leaves a mix that the two-key ring reads; the work resumes
where it stopped. Destroying the old root is what makes remnant blocks on flash
unreadable. Storage roots and heartbeat keys rotate **monthly**, and on events:
theft of a box, card or network credential, release from quarantine, a change of
who holds the site admin role, and suspicion. Rotation does **not** help against
a copied card, which holds what is needed to ask for the next generation:
revocation and destroying the roots do.

## Where the key lives

| Choice | Card stolen | Whole box stolen | Reboot while offline | Cost and catches |
|---|---|---|---|---|
| **(a)** key file on the card | **no protection** | **no protection** | works | free. **It is not encryption in any useful sense**; for tests and development only, and it must say so at start |
| **(b)** secure element or TPM unwraps the root | protected | **weak alone**: the box boots and the chip unwraps for whatever runs | works | a part, a driver, provisioning. Key stays in the chip; the unwrapped root is in memory. Needs secure or measured boot against a thief who changes the software. An I2C bus can be probed |
| **(c)** Pi 5 one-time-programmable key with signed boot | protected | protected only against booting other software; our own signed software still unlocks | works | irreversible fusing; a mistake can disable the board. **All details unverified**, including whether root software can simply read the key |
| **(d)** root held by the server, released at boot | protected | protected **after revocation**, or always if a person approves each unlock | **locked until reconnected** | no hardware. Availability depends on the server |
| **(e)** (b) or (c) **and** (d): root = HKDF(hardware share, server share) | protected | protected: revocation works, and the card is useless away from its board | locked until reconnected | both costs. Strongest short of (b)+(c)+(f)+(d) |
| **(f)** network-bound: a share re-derived with a key server on the site network | protected **away from that network** | protected away from that network | works if the key server is up and no other share is needed | a second machine per site and a new primitive (below). Says nothing about **which** machine is asking |

What the chips in (b) can do (AES, P-256, wrapping) is from datasheets and
**not tested here**.

### Network-bound unlock (option f)

The Tang/Clevis idea, a McCallum-Relyea exchange. In a group with generator `G`:

```text
 provisioning   key server holds secret s, publishes S = sG
                box draws c, keeps C = cG and S, derives K = cS, discards c and K
 every boot     box draws e, sends X = C + eG
                key server returns Y = sX
                box computes K = Y - eS            (= scG)
```

`K` never crosses the network, and the key server sees only the blinded `X`, so
it never learns `K`. A wrong or false reply gives a wrong `K`, which the canary
catches. The provisioning value `S` must be authentic. It needs a prime-order
group with point addition and subtraction in constant time: X25519 cannot do
this and no repository crate exposes such an API, so it is new work with its own
review.

**Every received point is validated before it is used**: `X` by the key server,
`Y` and `S` by the box, and a stored `C` when it is read back. A point is
refused if its encoding is not the canonical one, if it is the identity, or if
it is not in the prime-order group (use a prime-order encoding, or check
subgroup membership). Without this a small-order or off-group `X` can make the
key server leak bits of `s`. Scalars are non-zero and reduced. The key server
also **rate limits** requests, per source address and in total, and records
refusals; over the limit it answers nothing derived from `s`.

**Its weaknesses, plainly.** The key server authenticates nobody. A cloned card
on the same network, for example placed there by an insider, derives the same
`K`. The network credential is on the card, so a thief within radio range of a
site Wi-Fi that can reach the key server is "on the network". A thief who takes
the key server too has both. Alone, it gives no per-box revocation and leaves
the server no place to enforce a lease check.

### The options

| Option | Routine reboot | Stolen box or card elsewhere | Cloned card on the site network | Reboot with no server link |
|---|---|---|---|---|
| server unlock, approved by a person | a person every time | stays locked | stays locked unless the approver accepts a wrong fingerprint | locked |
| network-bound only | no person | stays locked | **unlocks** | unlocks |
| **network-bound and an automatic server share** | no person | stays locked | refused while the real box's lease is live; **unlocks if the real box is off long enough** | locked |
| hardware binding (secure element, TPM, signed boot) | no person on its own | card: locked. Whole box: unlocks | stays locked (no hardware key) | unlocks |
| network **and** hardware (and server share) | no person | stays locked | stays locked | locked with the server share |

### Recommendation

**Network-bound plus the lease check now; hardware binding later.** Here
`root = HKDF(server share | network share)`: the site key server gives the
network share, and the server releases its share **without a person** after its
checks: device `Active` and unrevoked, lease check, a boot counter above any
seen, matching trust anchors, rate limits. A routine reboot on the site network
needs nobody. A box taken elsewhere cannot unlock. Revocation still works,
because the server share is destroyed.

A **person, the site admin**, approves pairing, recovery (new or lost network
share, restored server, replaced box), release from quarantine, and any unlock
the automatic rules refuse. Until the group primitive exists, every unlock is
approved by the site admin, bound to the request fingerprint.

**Unexplained reboots are tamper signals.** A boot not preceded by a clean
shutdown record or a known power event is recorded. More than one in a day, or
one with a network or location change, stops automatic release until the site
admin looks at the box.

**Later: hardware binding.** A secure element or TPM adds a key that cannot be
copied off the card, so a clone is useless anywhere, but the chip serves
whatever software runs on that board. Secure boot adds refusal to run changed
software; its details on a Pi 5 are unverified. With hardware, unlock needs the
network **and** the hardware.

**Network isolation (recommended requirement).** Boxes on their own network or
VLAN that reaches only the server and the key server; the key server wired and
not reachable from general Wi-Fi.

**The price of this default.** After a power cut with no server link, the box is
locked: it prints nothing, not even work queued before the cut, and accepts no
local jobs. This narrows DIO08 promise 1, which holds only until the next
reboot. Dropping the server share would avoid that, and would also drop
revocation and the lease check.

### Unlock protocol (proposed)

1. Boot to **locked**: network, heartbeat and unlock only. No store is opened.
2. The box sends a signed request (PRN28
   D-2, D-4) carrying a fresh ephemeral X25519 public key, its durable boot
   counter and a fresh random boot salt. It shows a **fingerprint** of exactly
   these: the first 80 bits of SHA-256 over a domain string, the device id, the
   boot counter, the salt and the public key, printed as text and a symbol, as
   at pairing (PRN28 D-1.4). Printing it
   needs no stored data. 80 bits, because an attacker can grind a salt cheaply.
3. The server releases only to a device that is `Active`, unrevoked, allowed by
   policy (the automatic rules above, or a person), and within rate limits.
   **A person's approval binds to one exact request**
   (its digest). The approver reads the fingerprint from the box in front of
   them and compares it with the one the web UI shows; approving "box X" in the
   abstract is not possible. A clone's request has another fingerprint.
   **Lease check:** no key is released while the previous boot's lease
   (DIO08) is still live. A request needing a
   person is denied and the device is quarantined. An automatic request is
   denied until the lease lapses, because every quick power cycle arrives under
   a live lease; if the old boot proves alive meanwhile (D-4 challenge), the
   device is quarantined. A request with a lower boot counter is answered only
   with such a challenge. Every request and decision is audited.
4. The reply carries the ring of server shares (whole roots until the network
   share exists), sealed to that ephemeral key, and is signed by
   the server's **`unlock` key**. The transcript:

   ```text
   request_digest = SHA-256("CA-UNLOCK-REQ-v1\0" | request)
   shared         = X25519(server ephemeral secret, box ephemeral public)
                    (all-zero output refused)
   K              = HKDF(salt = request_digest, ikm = shared,
                    info = "CA-UNLOCK-KEY-v1" | device id | box public | server public)
   anchor_hash    = SHA-256(len(pin) | pin | len(root public key) | root public key
                    | len(address) | address)        // each len is u16, little-endian
   sealed         = XChaCha20-Poly1305(K, random nonce,
                    AAD = request_digest | len(anchor_hash) | anchor_hash, key ring)
   signature      = Ed25519("CA-UNLOCK-REPLY-v1\0" | request_digest | len(anchor_hash)
                    | anchor_hash | server public | nonce | sealed | server time)
   ```

   The `unlock` key is **not** the TLS pin key: it is a separate Ed25519 key,
   certified by the offline root with role `unlock`
   so it can live apart from the
   web-facing process. A TLS terminator can then neither read the roots nor
   substitute one. It also signs the server time
   (DIO08), under `CA-SERVER-TIME-v1`.
   The reply is sealed to the ephemeral key of the approved request, so it
   opens nowhere else.

   **Trust anchors.** The signed request and the signed reply both carry
   `anchor_hash` (above), covered by each signature and, in the reply, by the
   AAD. The box computes its own value and refuses a reply that carries another
   before opening it. The server refuses a value other than the one it
   provisioned; the box keeps it in the sealed state log and fails closed on a
   change. A card writer who replaces the anchors and points the box at another
   server gets no roots and cannot open the old stores. Changed **software**
   can skip all of this (no secure boot).
5. The box holds the ring in memory. It never writes a root, wrapped or not.
6. On open, a sealed **canary** file tells a wrong key from a damaged store.

**Root keys are excluded from server backups**, or "destroyed" would be false:
they live in a key store of their own that no backup, snapshot or replica
retention outlives. A server restored from backup therefore may not hold a
box's root; that box is re-enrolled and its open jobs are re-issued from the
server's records, which are the truth.

The server creates its share (until phase 2b, the whole root) at pairing
approval and keeps it sealed under its own secrets. It already knows everything
on the box, so holding this adds little to what a compromised server loses.

### A stolen box

Mark the device `Revoked`: every request is refused, and the server **destroys
its copies of that box's roots or shares**. The data is then unreadable, on the condition
that the thief had not already obtained the root: by an unlock approved or
automatic before revocation, or from a running box's memory. Then change the
network credential, void the outstanding serials
(PRN28 D-11) and re-enrol a replacement
with new keys.

## Memory and operating system hygiene

| Rule | Limit of the claim |
|---|---|
| keys, key rings and decrypted buffers are `Zeroizing`; secret types have no `Debug` or `Clone` | copies made by the allocator, compiler or kernel may survive |
| no swap; if a board needs it, encrypted swap with a key drawn at boot | |
| no hibernation | |
| core dumps off (`RLIMIT_CORE` 0 and the service manager's limit); no crash uploader | |
| no interactive console or login on the service box; debug ports and unused services disabled | a UART or a modified card can re-enable them without secure boot |
| temporary files and rasters on memory file systems only | |
| `mlock` of key pages | wanted; needs a platform call in the program, not in a library |
| errors and logs carry no key, plaintext or envelope bytes | enforced by types and a secret-absence test |

The box locks (drops keys, restarts into locked) on a `Revoked` answer. Locking
after a long silence from the server is a setting, **off** by default: it would
break offline printing. A further option, **lock on change**: lock when the
printer detaches, the power source changes, or the network changes. It catches
a box carried off while running, at the price of an unlock after a replugged
cable; a thief who moves printer, power and network along with the box avoids
it.

**Software updates are not signed by anything specified here.** Whatever can
replace the box's software gets its keys. Requirement: a box installs only
updates signed by an offline release key, with a version that cannot go
backwards. The mechanism needs its own specification (future); until it exists,
updates are a manual act of a person.

## Fakes and fault matrix

`FaultyKeyProvider` takes a DIO00 `FaultPlan`. Faulty `Random`, `RecordSource`
(`FaultyRecordStore`) and `LogMedium` (`FaultyMedium`) wrap the layer's inputs.
Every row has a handling test and a recovery test.

| Id | Fault | Handling | Recovery asserted |
|---|---|---|---|
| K-01 | key unavailable at boot (locked, awaiting approval) | no store opened; no job accepted; heartbeat says locked | approval: stores open, every acknowledged record present |
| K-02 | unlock server unreachable | stays locked; bounded backoff with jitter; nothing written | server back: unlocks, queued work prints once |
| K-03 | lost or repeated unlock reply | retry with a new ephemeral key; old reply rejected | second exchange succeeds |
| K-04 | wrong key | canary fails; nothing opened, erased or salvaged | correct key: all data intact, byte-identical medium |
| K-05 | revoked | keys dropped, locked, no retry storm | a replacement enrols with a new key |
| K-06 | key rotated mid-run | new writes use the new generation; old still read | compaction completes; old generation reported unused, then retired |
| K-07 | ring lacks a generation in use | `MissingKey`; fail closed | key restored: opens unchanged |
| K-08 | tag mismatch: flipped or swapped ciphertext, with a valid CRC | `Unauthentic`; no state built; security anomaly | restored medium opens; or a person salvages and the loss is reported |
| K-09 | record removed, reordered, duplicated, or taken from another store | `OutOfChain` or `Unauthentic` | as K-08 |
| K-10 | snapshot part or trailer removed | refuse | as K-08 |
| K-11 | nonce state lost: crash at every medium call, then reopen | nothing to restore; new session | a recording test sees no repeated (key, nonce) across all sessions |
| K-12 | random source fails | seal refused, store says why | source back: append succeeds |
| K-13 | random source repeats | accepted by design | no repeated nonce for differing input |
| K-14 | crash during rotation, at every call | reopen with both keys | rotation finishes; no record lost or left old |
| K-15 | old image restored | box cannot tell; server cursor check holds lanes | a person releases; no printed job repeated by the server |
| K-16 | hardware provider errors (when built) | stays locked, reports `Hardware` | part answers: unlocks |
| K-19 | site key server down, or its key lost | locked, bounded backoff; lost key: recovery by the site admin | key server back: unlocks; after recovery the box is re-enrolled |
| K-20 | cloned card on the site network | refused while the real lease is live; quarantine if both are alive | site admin releases; real box unlocks |
| K-21 | repeated unexplained reboots | automatic release stops | site admin approves; automatic again after a stable period |
| K-18 | older secrets file, trust bundle or one store put back | refused: below the floor or behind the journalled head | current copy restored: opens; revoked entries stay revoked |
| K-17 | a copied card asks for the roots while or after the real box runs | fingerprint does not match the box; while the old lease is live: denied, quarantined | the site admin releases; the real box unlocks with a new request |

The existing `record-log`, `idempotency-store` and `durable-queue` crash,
property and store-fault tests **run again through `SealedSource`**, unchanged
in what they assert. Server-side hostile cases (unlock for a revoked,
quarantined or cloned box; replayed request; unlock flood) join
PRN29.

## Properties and tests

| Id | Property | Mutant it kills |
|---|---|---|
| EAR-P1 | replay returns exactly the appended plaintexts, across crashes and compaction | skips a record that fails to open |
| EAR-P2 | no (key, nonce) pair seals two different inputs, over any crash, clone and restore schedule, with a repeating random source | nonce = counter, or = log sequence number |
| EAR-P3 | any change, swap, removal (except a suffix) or insertion by a party without the key is refused | AAD without the predecessor |
| EAR-P4 | no plaintext record and no key byte appears on the medium | seals only new records, not snapshots |
| EAR-P5 | a key error never changes the medium beyond `record-log`'s own recovery | treats wrong key as an empty store |
| EAR-P6 | after rotation completes, every record opens with the new ring alone | compaction copies ciphertext |
| EAR-P7 | logs and errors contain no secret | `Debug` on a key |
| EAR-P9 | no rollback of one file or store brings back a revoked token or key | floors kept in an unsealed file |
| EAR-P8 | a root is released only for the exact request that was approved | approval stored per device, not per request |

E3 as numbered; E4 on the envelope decoder and `SealedSource::replay` over
arbitrary ciphertext streams; hostile: short and huge envelopes, `seq` near
`u64::MAX`, unknown version and generation; known-answer tests of the envelope
against an independent encoder; coverage 95%. E5: AAD encoding injectivity and
the envelope round trip are Warrant candidates; secrecy and the protocol are
`not-yet-provable`.

## The reused crates

Read from the source, not audited:

| Crate | State today | Needed |
|---|---|---|
| `chacha20-poly1305` | has XChaCha; tag compare written for a fixed schedule with IR-audit hooks; uses `std`; some `allow(unsafe_code)` for those hooks; the XChaCha calls use the allocating path | `no_std + alloc`; review of the XChaCha path and its wiping; independent review |
| `hkdf`, `hmac`, `sha256`, `zeroize` | `std`; `zeroize` contains `unsafe` volatile writes | `no_std + alloc` |
| `ct-compare` | fixed-scan compare behind a volatile boundary | `no_std` attribute |
| `x25519` | **chosen** for unlock: its only exchange function refuses the all-zero output; already used by the TLS 1.3 and vault crates; has a Warrant pilot (functional cases, no constant-time claim) | `no_std`, `forbid(unsafe_code)`, constant-time review. The repository's second X25519, `curve25519`, is not used: it also exposes an unchecked `x25519` |
| `ed25519` | used to verify the unlock reply | the PRN16 review |
| `csprng` | OS randomness, `std` | used only by the program that implements `Random` |
| `vault-key-custody`, `vault-sealed-store` | an at-rest layer and custodian trait over `storage-core` | not reused: they are keyed-object stores, not logs, and target another program. Their ideas are |

"Constant time" here means **written to be**, and tested as far as VER06a-style
targets go. Nothing is proved at gate level.

## Weakness matrix rows

[VER15](VER15-weakness-registry.md) v2 has 208, 326, 327, 330, 20 and 502. The
others below are **proposed** for the registry (VER00 §8.2). Every row is
`open`: nothing exists.

| CWE | Class | How it is met | Evidence planned |
|---|---|---|---|
| 311, 312, 313 | missing encryption; cleartext storage, in a file | records, blobs and secrets sealed; the cleartext list above is the explicit exception (**open** for device key and network credentials) | EAR-P4; disk-image scan after a run |
| 321, 798 | hard-coded key or credential | roots are random per box from the provider; none in source or image | source and image scan |
| 323, 329 | nonce or IV reuse; predictable IV in CBC | hedged nonce; no CBC (329 excluded) | EAR-P2, K-11, K-13 |
| 326, 327 | weak or broken cryptography | 256-bit XChaCha20-Poly1305, HKDF-SHA256; no AES tables, ECB or CBC | allowlist audit; vectors |
| 353, 354 | no integrity check, or improper check | AEAD over chained AAD; fail closed. Suffix truncation and rollback **not** covered | EAR-P3, K-08 to K-10, K-15 |
| 330 | weak randomness | OS source behind `Random`; reuse does not depend on it | K-12, K-13 |
| 208 | timing | constant-time tag compare; no secret-indexed tables | VER06a-style targets; `tested`, not proved |
| 226, 244 | secrets not cleared before release | `Zeroizing`; no swap or dumps | review; **partial** by nature |
| 532 | secrets in logs | types without `Debug`; scrubbed errors | EAR-P7, secret-absence test |
| 20, 502 | hostile stored data | strict bounded envelope decoder, opened only after the tag | fuzz, hostile tests |

## Phasing

| Phase | Builds | Protects |
|---|---|---|
| 0 | data minimisation, volatile logs, no swap or dumps, memory-only rasters | less to take; **nothing encrypted** |
| 1 | `key-provider`, `FaultyKeyProvider`, `sealed-records`, blob sealing, file provider (a) | the machinery only; **no protection** against theft, and it says so |
| 2 | unlock protocol, server key store, fingerprint approval, rotation, revocation, against the fake server first | **meets the requirement** for a stolen card or powered-off box |
| 2b | group primitive, site key server, network share, automatic release with lease check | the same, without a person at routine reboots |
| 3 | hardware share (b or c) with secure boot: choice (e) | card useless off its board; changed software detected, if boot verification holds up in testing |

The requirement is **not met before phase 2**. In [PRN00](PRN00-composable-print-stack.md)
the layer sits between L9 (the durable stores) and `LogMedium`. It adds nothing
to milestone 1; phase 1 follows milestone 2's stores, phase 2 goes with the
DIO08 server work of milestone 6.

`sealed-records` and `key-provider` are `no_std + alloc`,
`#![forbid(unsafe_code)]`, `"capabilities": []`. The program supplies the
provider, randomness and medium.

## Decisions, 2026-12-23

| Subject | Decision |
|---|---|
| key rotation | monthly, plus event-driven |
| who approves pairing, unlock where required, recovery, quarantine release | the site admin |
| secure boot or secure element | later, not now |
| network-bound unlock | to be offered; recommended above as the default with the lease check |

## Open questions

| Question | Default, pending |
|---|---|
| accept network-bound plus server share as the default | yes, as recommended; site-admin approval until phase 2b |
| must the box print after a reboot with no server link | no: locked until reconnected |
| may an automatic unlock wait for the old lease instead of quarantining at once | yes (quarantine on proof of two live boots) |
| who runs the site key server, and on what machine | open |
| are boxes on their own network or VLAN | recommended requirement |
| lock on change, lock after long server silence | off |

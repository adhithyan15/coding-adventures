# DB05e1 — Encode durable flash mapping records

Specify the first portable metadata record for DB05e. A `Publish`
record installs one exact logical owner when admitted during replay. A
`Lose` record identifies the specific earlier publication to invalidate.
Each successful publication receives a durable sequence number that
survives controller restart. The previous owner is therefore described
by its publication sequence across address reuse, never by an in-memory
identity. [Fenced simulated loss](DB05d2c6b2b2b-ftl-fenced-loss-record.md)

## Record layout

Every record occupies exactly 52 bytes. Use explicit little-endian
encoding. The checksum is CRC-32C with the Castagnoli polynomial and
is stored as an unsigned 32-bit little-endian value.

| Byte offsets | Meaning |
|---|---|
| 0–3 | ASCII `FTLM` |
| 4 | Version 1 |
| 5 | Kind `1` for `Publish` or `2` for `Lose` |
| 6–7 | Reserved, both zero |
| 8–15 | Nonzero unsigned record sequence |
| 16–23 | Nonnegative logical page address, signed 64-bit domain |
| 24–31 | Nonnegative physical page address, signed 64-bit domain |
| 32–39 | Completed physical erases of the owning block, within `0...9007199254740991` |
| 40–47 | Prior publication sequence |
| 48–51 | CRC-32C of the preceding 48 bytes |

`Publish` permits prior sequence zero when it claims the logical page
was unowned. Otherwise its prior sequence is strictly less than its own
record sequence. `Lose` requires a positive prior sequence strictly below
its own. Both records describe the affected address and physical erase
count. Replay will require `Publish` to name the current logical owner's
sequence and validate the new physical owner independently. For `Lose`,
replay will compare the sequence, physical page and erase count with the
current owner before removing it.

## Codec and admission

The Go library `ftl-mapping-record` exposes a `Record` value with the six
fields `Kind`, `Sequence`, `Logical`, `Physical`, `CompletedErases`, and
`PriorPublication`, plus `Encode(Record) ([52]byte, error)` and
`Decode([]byte) (Record, error)`. Use `int64` for both addresses, `uint64`
for both sequences and erase count, and a `Kind` byte enum with
`Publish` and `Lose`.
Use the standard library encoding and CRC-32C after checking a pinned
check value with an independent bitwise oracle. Compare exact frame
bytes, native round trips, typed refusals and fixed mutation controls.

Decode validates length, magic, version, reserved bytes, kind, checksum,
and field constraints in that order. Use `ErrLength`, `ErrMagic`, `ErrVersion`,
`ErrReserved`, `ErrKind`, and `ErrChecksum` for framing refusals. A refusal
returns a zero record.
Encode validates kind then fields, returning a zero frame on refusal.
Field validation uses sequence, logical page, physical page, completed
erase count, and prior publication order. Use `ErrSequence`, `ErrLogical`,
`ErrPhysical`, `ErrEraseCount`, and `ErrPriorPublication` respectively.
A decoded record owns only
scalar fields. Changing the input bytes after decoding leaves it intact.

Check the exact `123456789` CRC-32C value `0xe3069283`, a portable frame
for each kind, exact changes to all 416 bits, every truncation offset,
trailing bytes, minimum and maximum values, and shape-valid corruptions
with deliberately recomputed checksums. Seed round trips, raw frame fuzz,
and field fuzz with fixed budgets. Record both command lists, race, vet, Linux/386,
Windows compilation and clean-controlled mutation witnesses.

## Portable byte examples

Publish sequence 1 with zero addresses, erase count and prior sequence.

```text
46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434
```

Lose with sequence `0x0f0e0d0c0b0a0908`, logical `0x0102030405060708`,
physical `0x5152535455565758`, erase count `0x001f1e1d1c1b1a19`, and prior
publication `0x0001020304050607`.

```text
46544c4d0102000008090a0b0c0d0e0f08070605040302015857565554535251191a1b1c1d1e1f000706050403020100152e0bf7
```

The checksum detects accidental frame damage. NAND publication and
recovery determine when a complete record is eligible for replay. A
persisted prefix can coincidentally contain the final bytes when its
unwritten suffix equals the erased bytes. DB05e2 will require an explicit
media-ready observation alongside the codec before claiming durability.

## Go verification

The independent bitwise CRC-32C oracle matched 66,776 exact frames,
including 33,316 publications and 33,460 losses. It also matched 1,990
exact typed refusals across all 11 error classes. Checks include every
bit of two representative frames, every truncation point, header
precedence and malformed scalar fields behind recomputed checksums.
The runtime SHA-256 is
`0ccbbf33e662667bec1f916566da68a046c1546aa30aac64205df9a83750cdd6`.

On Linux both command lists passed with 100% statement coverage,
race and vet. The independent operator reran 100,000 raw-frame and
100,000 structured-field fuzz inputs. The structured target checks a
separate typed oracle and CRC implementation. All four disposable
mutations failed at their selected assertions. Native tests passed
under QEMU Linux/386 and the Windows/amd64 test binary compiled.
Native Windows execution remains pending.

The emitted Linux recipe passed from a clean path with spaces. The
5,965-node graph and 5,964 Linux recipes add only this leaf and its
commands. The package needs no other repository package or fixture.

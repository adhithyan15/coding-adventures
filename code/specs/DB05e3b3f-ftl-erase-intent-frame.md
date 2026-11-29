# DB05e3b3f — Portable NAND erase-intent frame

Encode one retained erase intent in 52 bytes. The frame fits the same
page payload width as the [mapping frame](DB05e1-ftl-mapping-record-codec.md).
Its distinct magic identifies the record family. Both types retain the
next byte for the page's terminal commit marker in the later slot
composition. The frame represents evidence from the
[capture](DB05e3b3e-ftl-erase-intent-capture.md) API.

| Offset | Field |
|---|---|
| 0–3 | ASCII `FTLE` |
| 4 | Version `1` |
| 5 | Erase intent kind `1` |
| 6–7 | Unsigned page count, little endian |
| 8–15 | Nonzero unsigned record sequence, little endian |
| 16–23 | Signed nonnegative block ordinal, little endian |
| 24–31 | Unsigned completed-erase generation, little endian |
| 32–47 | Stale mask, physical page `p` in byte `32 + p/8`, bit `p%8` |
| 48–51 | CRC-32C of bytes 0 through 47, little endian |

Support one through 128 mask positions. At least one bit is set, and all
bits beyond the declared width are clear. Admit the full unsigned
sequence range except zero and generation zero through `2^53−1`.
Device-relative block and mask-width checks remain with the role
qualifier. CRC-32C detects damaged frame bytes within this modeled
boundary. Its standard check string `123456789` has value `0xe3069283`.

For the Go profile, expose `Encode` and `Decode` in
`code/packages/go/ftl-erase-intent-record`, operating on the shared
`RetainedIntent` type. Encode validates sequence, block, generation, width
and the presence of a stale page in that order. Decode checks exact length,
magic, version, kind and checksum, then sequence, block, generation, width,
unused bits and the presence of a stale page. Report distinct typed
refusals and return an all-zero frame or zero intent on error. A decoded
mask owns its storage, and decode allocates it after validation.

## Reference frames

For nine pages, stale at 0, 7 and 8, with sequence `0x0102030405060708`,
block 3 and generation `0x0001020304050607`, the CRC is `0x33dbc9f9`.

```text
46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33
```

For 128 pages, stale at 0, 8 and 127, with the maximum sequence, block 0
and generation `2^53−1`, the CRC is `0x4a49ccdf`.

```text
46544c4501018000ffffffffffffffff0000000000000000ffffffffffff1f0001010000000000000000000000000080dfcc494a
```

## Verification

Pin at least one external frame and use an independent bitwise CRC-32C
oracle. Enumerate all small masks and check byte boundaries, page 127,
signed and unsigned edges, canonical re-encoding, detached results and
multiple-fault priority. Add sized and recomputed-checksum corruption
cases, guided raw decode and round-trip fuzzing, race and vet. Use
clean-controlled faults for wrong bit order, unchecked tail bits and a
weakened checksum. Recognize mapping frames separately in the mixed
slot composition.

## Local verification

Commit `471ba07f397` matched 10,222 independent encoding decisions and
10,141 detached, canonical round trips. The bitwise CRC oracle checked
all 832 single-bit changes across two frames, 119 other lengths and
field refusal order with recalculated checksums.

The emitted recipe passed in a clean path with spaces at 100% statement
coverage, with race and vet. The two guided campaigns passed 100,000
inputs each. Three controlled mutations exercised the checksum, unused
tail bits and mask order. The complete Linux 386 tests ran under QEMU,
and the Windows amd64 tests cross-compiled.

The graph gained one package and one Linux recipe. All preceding rows
matched, and the new Go module resolved its two local dependencies.

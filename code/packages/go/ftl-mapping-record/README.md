# ftl-mapping-record (Go)

`ftl-mapping-record` encodes and decodes the fixed 52-byte DB05e1 mapping
record. It is a standard-library-only leaf. The checksum is CRC-32C with the
Castagnoli polynomial, written little-endian after the 48-byte record body.
The frame contains only scalar values, so successful decoding retains no
reference to the caller's byte slice.

```go
record := ftlmappingrecord.Record{
    Kind:             ftlmappingrecord.Publish,
    Sequence:         1,
    Logical:          12,
    Physical:         20,
    CompletedErases:  3,
    PriorPublication: 0,
}
frame, err := ftlmappingrecord.Encode(record)
if err != nil {
    return err
}
decoded, err := ftlmappingrecord.Decode(frame[:])
```

`Publish` may use prior sequence zero for an unowned logical page. `Lose`
requires a positive prior publication sequence. Both require that the prior
sequence is strictly less than the record sequence. Address fields use
nonnegative signed 64-bit values, and the erase count is capped at
`9,007,199,254,740,991` for exact cross-language representation.

Decode refuses malformed frames in the order length, magic, version, reserved
bytes, kind, checksum, then field constraints. Encode validates kind followed
by sequence, logical address, physical address, erase count, and prior
publication. Errors are stable sentinels. Refusals return zero-valued output.
CRC protects framing and accidental damage. Replay separately decides whether
a completed record describes the current mapping owner.

The native tests compare both published portable examples against exact frame
bytes and an independent bitwise CRC-32C implementation. They flip each of the
416 frame bits, check all 52 truncation lengths and an extra trailing byte,
recompute checksums for malformed field cases, exercise numeric boundaries,
and run seeded round trips plus raw-frame and field fuzz targets.

## Verification

Run from this module directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh BUILD
go test -run=^$ -fuzz=FuzzRawFrame -fuzztime=30000x -parallel=2
go test -run=^$ -fuzz=FuzzRecordFields -fuzztime=30000x -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
GOARCH=386 go test -exec=/path/to/qemu-i386 ./...
GOOS=windows GOARCH=amd64 go test -c -o /tmp/ftl-mapping-record.test.exe
```

The fixed seed round-trip suite checks 12,000 valid records. Separate fuzz
targets bound raw frames to 256 bytes and exercise arbitrary scalar fields.
The clean-controlled mutation tool requires the exact named assertion to fail
for a bad magic, a wrong checksum span, an equal prior sequence, and an erase
count above the portable limit.

## Validation evidence

With Go 1.26.1 and `GOTOOLCHAIN=local`, both native command lists passed with
100% statement coverage, race detection, and `go vet`. The suite checked both
portable example frames, the `123456789` CRC-32C check, all 416 single-bit
changes, all 52 truncation lengths, a trailing byte, five checksum-recomputed
invalid-field cases, and 12,000 fixed-seed record round trips. The raw-frame
and field fuzz targets each passed 30,000 inputs. All four clean-controlled
mutations failed at their named assertion. Tests executed under Linux/386
QEMU, and a Windows/amd64 test binary cross-compiled. Native Windows execution
was not performed.

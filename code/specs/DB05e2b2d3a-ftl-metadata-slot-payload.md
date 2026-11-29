# DB05e2b2d3a — Encode the complete physical metadata slot payload

Expose one pure operation in the Go mapping-record page package. The
guarded metadata writer needs the full NAND request bytes before it
applies a physical program cut. The isolated slot transition already
builds these bytes internally. [Record frame](DB05e1-ftl-mapping-record-codec.md) · [Isolated slot](DB05e2a-ftl-mapping-record-page.md)

```go
func EncodeSlot(record ftlmappingrecord.Record) ([ftlmappingrecord.FrameSize + 1]byte, error)
```

Use the admitted frame encoder with its existing validation order. An
accepted result is the unchanged frame followed by the zero commit
marker. Every refusal returns the zero array and the codec's typed
error. The caller owns the result array. Have the isolated slot
programmer use the same encoder before applying its current NAND cut.
Keep existing refusal precedence and program outcomes observable.

Compare the exact bytes, including a terminal zero and untouched
frame checksum. Test valid publication and loss records, simultaneous
invalid fields, retained results, and every existing isolated program
cut. Verify that encoding produces the same bytes as a completed
program on an erased page and that admitted prefix cuts preserve the
expected missing commit marker. Run independent bounded, signed-bound
and seeded checks, fixed fuzz, clean-controlled mutations, both
command lists, race, vet and architecture checks.

## Go verification

The independent bitwise CRC32C model matched 432 complete payloads,
15,193 exact typed refusals, and 24,192 isolated media-cut outcomes.
It checked every valid strict prefix for each admitted payload and
compared retained arrays and the full-frame marker. The runtime SHA-256
is `1d67df492d656531a5249e993905cfa5047b3afdb9c91e7eb0ba7823a8131809`.

Both command lists passed on Linux with complete statement coverage.
Race, vet, and six clean-controlled mutations passed. Each of the three
fuzz targets completed 100,000 inputs. Linux/386 ran in QEMU and a
Windows/amd64 test binary compiled. Native Windows execution remains
pending.

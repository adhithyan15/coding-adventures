# DB05e4c10c3g7c3f2 — Select the FTLC checkpoint codec

Read either admitted checkpoint format through one pure entry point.
Keep the full typed checkpoint result and the exact final mixed sequence
for the eventual authority comparison. Both wire formats and the errors
of each existing codec remain owned by their respective packages.

## Native boundary

Add Go `ftl-metadata-mixed-checkpoint` with two operations.

```go
type Version uint8

const (
    Legacy Version = 1
    LeadIntent Version = 2
)

type Checkpoint struct {
    Version Version
    Legacy ftlmetadatacheckpointrecord.Record
    Lead ftlmetadataleadcheckpointrecord.Record
    MixedSequence uint64
}

func DeclaredLength(prefix []byte) (int64, error)
func Decode(frame []byte) (Checkpoint, error)
```

Select the lead codec when byte 4 is available and exactly 2.
For all other byte patterns use the legacy operation, including malformed
magic, unknown versions, and truncation. Let the selected codec determine
the error order. Forward the selected codec's exact error and zero length on a
declaration refusal. Forward the exact lower error and return a zero
checkpoint on a decode refusal.

On an admitted legacy frame, use the existing replay-order restoration
and report zero for an absent final record. On an admitted lead-intent
frame, report the settled FTLR sequence from the decoded final record.
Only the selected typed field is populated. The result owns its codec
projection independently of the input. Encoding stays with the individual
codecs. Bank or predecessor checks remain with the later bank reader.

## Evidence

Use independent portable frames for both codecs, covering no terminal
record, each admitted terminal family, owner ordering and full limits.
Compare exact declaration and decode results with the selected lower
codec for admitted frames and malformed shapes. Cover every possible
version byte, all short header positions, length/CRC precedence, and
values near the sequence ceiling. Retain refusal zero values and mutate
input bytes after decoding. Use guided fuzzing, named selection and
rank controls, both build recipes, tidy, race, vet, Linux/386 execution,
and Windows AMD64 compilation.

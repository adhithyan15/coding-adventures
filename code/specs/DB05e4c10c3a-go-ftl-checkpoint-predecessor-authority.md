# DB05e4c10c3a — Encode checkpoint predecessor erase evidence

An interrupted erase can make an obsolete bank unreadable while the new
bank remains intact. Bind the exact predecessor generation and its
leading block's completed-erase count to the new checkpoint authority.
Recovery can then check physical evidence before treating the unreadable
bank as obsolete. [Version-one authority](DB05e4c4-go-ftl-checkpoint-bank-authority.md) ·
[Physical publication](DB05e4c10b-go-ftl-program-checkpoint-bank.md)

Extend `ftl-checkpoint-bank-authority` with a separate version-two codec.

```go
type Successor struct {
    Authority             Record
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func EncodeSuccessor(value Successor) ([]byte, error)
func DecodeSuccessor(frame []byte) (Successor, error)
```

Use the same 52-byte width, FTCA magic, bank field and base fields. Set
the version to 2. Store the predecessor generation at `[32:40]` and the
leading physical block's completed-erase count at `[40:48]`. Each is
unsigned little-endian. Preserve the zero reserved bytes at `[6:8]` and
the CRC32C over `[0:48]` at `[48:52]`. The predecessor bank is the opposite
of the admitted current bank. Require a nonzero predecessor generation
and a current generation of exactly predecessor plus one. Check the
adjacency by subtraction after validating the current generation so the
largest uint64 current generation remains encodable. Bound the leading
block count by the existing portable erase-count limit.

Decode width, magic, version, bank, reserved bytes, CRC, current
generation and checkpoint length in the established order. Then admit
the predecessor generation and erase count with distinct typed errors.
Encode checks the corresponding field admission order. Refusals return
nil bytes or zero `Successor`. Keep version-one frames and both existing
entry points byte-for-byte compatible. A later bank reader selects the
explicit version and still validates the complete checkpoint before
using a successor's fields.

Independently encode golden frames for both banks, a zero erase count,
the portable erase ceiling, and adjacent generations at uint64 extrema.
Cross missing predecessor, wrong adjacency, excessive wear, malformed
length, unsupported version and one-bit corruption at every frame byte.
Run both lists, race, vet, tidy, Linux/386, guided tests and clean
controls for accepting a generation gap or omitting predecessor bytes
from the checksum.

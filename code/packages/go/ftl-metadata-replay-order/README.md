# ftl-metadata-replay-order (Go)

This package admits committed FTLM mapping and FTLE erase-intent records in
one durable sequence. It stores the selected sequence and full canonical frame
as a value, so a retry is recognized by exact record identity rather than rank
alone. Callers can also supply a fixed-width frame already validated by its
family codec, including an FTLR frame. In that API, canonical family validity
and committed provenance are caller-owned preconditions.

`Admit` accepts sequence one on an empty cursor, advances only to the exact
successor, and recognizes only a byte-identical retry at the current sequence.
It reports typed shape, conflict, older, and gap errors. Record codecs retain
authority over field validation and their error identities pass through.

`NextSequence` returns one for the empty cursor, otherwise its exact successor.
At `MaxUint64` it returns zero and `ErrSequenceExhausted` without changing the
cursor. The last frame remains available for exact duplicate/conflict checks.

`RestoreCheckpoint` restores the exact final committed FTLM or FTLE observation
from an admitted checkpoint. It preserves the sequence and full canonical
frame, so an exact retry remains a duplicate and a different same-rank frame
remains a conflict. When no checkpoint last record exists, the caller keeps
the existing zero cursor and the normal first-sequence-one rule. Passing an
empty observation to `RestoreCheckpoint` returns `ErrShape`. Codec refusals
are returned unchanged.

`AdmitValidatedFrame` and `RestoreValidatedFrame` accept exact 52-byte frames
after a family codec has validated them and the caller has established their
committed provenance. They read the shared little-endian rank at bytes 8–15
and retain all frame bytes for retry identity. Rank zero returns `ErrShape`.
Both APIs support FTLM, FTLE, and FTLR without introducing codec dependencies.

Run `sh BUILD` with Go 1.26. The package uses local first-party Go modules only.

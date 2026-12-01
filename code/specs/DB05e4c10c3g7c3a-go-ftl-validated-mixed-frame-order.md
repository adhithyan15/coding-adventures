# DB05e4c10c3g7c3a — Order validated mixed FTL frames

Expose the existing mixed metadata cursor transition for frames already
admitted by a family codec. FTLM, FTLE, and FTLR all store a nonzero
little-endian sequence at bytes 8–15 of their 52-byte canonical frame.
Retain the entire frame for exact retry identity. The next selected-slot
adapter supplies family and commit evidence before using this boundary.

## Native boundary

Add two entry points to `ftl-metadata-replay-order`.

```go
func AdmitValidatedFrame(cursor Cursor, frame [52]byte) (Cursor, Outcome, error)
func RestoreValidatedFrame(frame [52]byte) (Cursor, error)
```

The caller owns proof that the frame is canonical for an admitted family
and that its committed provenance is known. This layer owns rank and full
frame equality. Read the little-endian rank at bytes 8–15. Rank zero
returns the existing `ErrShape`. Admit preserves the input cursor and
returns zero `Outcome` on refusal. Restore returns zero cursor on zero
rank. A nonzero restore retains the exact rank and frame, including when
the rank is the maximum unsigned 64-bit value.

| Input to Admit | Outcome |
|---|---|
| Empty cursor and rank one | `Accepted`, retains frame. |
| Current rank with identical 52 bytes | `Duplicate`, retains cursor. |
| Current rank with any different bytes | `ErrConflict`. |
| Lower rank | `ErrOlder`. |
| Exact next rank | `Accepted`, retains frame. |
| Higher rank with a gap or first rank above one | `ErrGap`. |

The maximum rank continues to allow exact retries. `NextSequence`
continues to return `ErrSequenceExhausted` there. Reuse one progression
implementation for the existing typed `Admit` and the new entry point.
Typed `Admit` and `RestoreCheckpoint` retain their current family
validation, canonicalization, error identities, and public signatures.
The module's dependencies and recipes stay intact. A later validated
three-family adapter supplies real FTLR frames.

## Evidence

Use independently pinned FTLM, FTLE, and FTLR bytes. Compare their exact
order outcomes against an independent bounded rank and byte model. Cover
restored high watermarks, exact and conflicting equal ranks across
families, zero rank precedence, maximum rank behavior, and mutation of
the caller's original frame after admission. Compare legacy typed and
prevalidated paths for both existing record families. Keep typed unknown
family and codec refusals as regression checks.

Keep named controls for accepting rank gaps and treating any same-rank
frame as a retry. Run both recipe lists, offline tidy, native race and
vet, 100,000 guided inputs, Linux/386 execution, and Windows AMD64
compilation. Verify selection of affected downstream packages and
unchanged graph edges before release.

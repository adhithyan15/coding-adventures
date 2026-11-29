# DB05e4b2a — Check the next metadata sequence before programming

Expose the next mixed metadata sequence without wrapping an exhausted
watermark. A restored checkpoint can reach the final rank even when
its current physical append window holds only a few pages.
[Restored replay watermark](DB05e4b1-go-restore-ftl-metadata-watermark.md)

Extend Go `ftl-metadata-replay-order`.

```go
func (cursor Cursor) NextSequence() (uint64, error)
```

Return one for the zero cursor and the next rank for other admitted
cursors. Return zero with `ErrSequenceExhausted` at `math.MaxUint64`.
Keep the cursor immutable and preserve all existing `Admit` decisions.
Known exact retries can still refer to the final durable frame.

Verify the empty, ordinary, penultimate and final ranks using real
mixed replay and checkpoint restoration. Match the emitted next
sequence to an actual accepted mapping or erase intent. Verify exact
duplicate and conflict decisions at the ceiling and zero sequence
refusal after attempted wrap. Run both lists, race, vet, tidy, 386,
guided inputs and controls for wrapping or treating the last legal
sequence as already exhausted.

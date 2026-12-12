# DB05e4b2b — Reserve an FTL metadata sequence before programming data

A checkpoint can put the logical append cursor at the final sequence
with erased metadata slots still available. A new publication then
requires a sequence that the on-media record cannot represent.
[Checked successor](DB05e4b2a-go-next-ftl-metadata-sequence.md) · [Durable write](DB05e3c2-ftl-durable-host-write.md)

Update Go `ftl-metadata-device`. Both public operations continue to
scan their existing append window. Keep the exact scan refusals and
use the checked `Cursor.NextSequence` for new publications. A private
operation taking the admitted window can serve the present scanner and
the later checkpoint path. Public entry points continue to own window
admission.

For a durable write, keep the unreachable-cut check first and the
full-window refusal immediately after scanning. With an available
slot, obtain the checked rank before invoking `WriteData`. Return
`ftlmetadatareplayorder.ErrSequenceExhausted`, the original device and
a zero receipt when the cursor has no successor. Carry the exact
admitted rank to the mapping record and receipt when the data command
acknowledges. Preserve all existing nonexhausted cut receipts.

For an erase intent, keep block qualification, window scan, authority
selection and exact reuse in their current order. A valid existing
intent is reusable at the sequence ceiling. For a missing intent, use
the checked rank before capturing a fresh authority. Preserve the
capture-before-full-window ordering when a rank is available. A
fresh request at the sequence ceiling returns the exact exhaustion
error, unchanged device and zero receipt.

Use checkpoint-restored cursors in the direct admitted-window tests.
Cross the final two ranks, each record family, occupied and available
metadata positions, every data cut, invalid lower write inputs, and
valid and conflicting existing intent reuse.
Compare the complete NAND media image and its program and erase
counters after a refused write and a refused fresh intent. Check the
existing physical append, cuts, restart and full-window behavior via
the public entry points. Keep one control for moving the successor
check below the data write and another for checking exhaustion before
intent reuse. Run both build lists, the retained and new guided
targets, native race, vet, tidy and 386.

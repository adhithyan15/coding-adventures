# DB05e4c10c1 — Retain the mounted checkpoint replacement evidence

Carry the precise last mixed record into a replacement checkpoint so its
first retry can be matched after a restart. Retain the active suffix's
unique erase intents so the publisher can compare them with the physical
erase generations before making the previous bank reclaimable.
[Mount and replay](DB05e4c9c-go-ftl-mount-checkpoint-and-replay.md) ·
[Quiet snapshot rule](DB05e4b4-go-ftl-capture-quiet-checkpoint.md)

Extend the result of `ftl-checkpoint-bank-mount.Mount` with these fields.

```go
HasLast       bool
Last          ftlmetadatarecordslot.Observation
SuffixIntents []ftleraseroleevidence.RetainedIntent
```

Use the checkpoint's retained observation when the suffix accepts no
new record. If there is a new acceptance, use the last one in physical
order. An empty checkpoint and empty suffix return `HasLast=false` and
a zero `Last`. Exact duplicates preserve the observation and never add
an intent to the suffix list. Return every newly accepted erase intent
from the selected suffix, in physical order, including ones followed by
a later mapping. Carry the checkpoint's last observation in `Last` when
it is still current. The selected checkpoint carries the quiet premise
for the prefix it replaced. The next admission step owns checking the
current physical generation and incomplete erase state for suffix intents.

Preserve the current read trace, errors, owner replay and cursor. The
intent masks in `Last` and `SuffixIntents` own distinct slices. No
returned state may reference callback storage or another result. An
error still returns zero State.

Use actual guarded NAND pages with both checkpoint orientations. Cross
empty streams, a checkpoint with its own last intent, an exact suffix
retry, multiple intent generations, a later mapping and a refusal after
partial acceptance. Compare the ordered result with an independent
record filter, and reconstruct the cursor from the returned observation
to verify exact retry identity. Mutate the returned mask and confirm
other result fields and a second mount preserve the original. Run both
lists, race, vet, tidy, 386, guided cases and named controls for counting
an exact retry twice or dropping an intent followed by a mapping.

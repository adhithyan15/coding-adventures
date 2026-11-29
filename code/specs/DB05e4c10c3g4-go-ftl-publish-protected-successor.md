# DB05e4c10c3g4 — Publish a protected Go NAND checkpoint successor

Publish a quiet successor from one captured NAND device. Bind the new bank,
generation, predecessor generation, and predecessor lead wear to the captured
checkpoint before issuing the first physical program.
[Protected slot writer](DB05e4c10c3g3-go-ftl-program-protected-checkpoint-slot.md)

## Native boundary

Add `ftl-checkpoint-protected-successor` with a `Publish` operation. Accept
the relocation device, metadata layout, retirement ledger, read-fault
profile, both physical bank lists, and a function that selects a NAND cut for
each planned slot. A nil cut function supplies a complete program.

Use `ObserveMedia` followed by `PrepareCapturedSuccessor`. Preflight the
target slots with protected raw reads from that same detached capture. Pass
the planned bank, generation, snapshot, and captured predecessor reference
to `ftl-checkpoint-bank-publish.PublishSuccessor`. Its ordered writes place
the checkpoint fragments before the final authority. Use
`ftl-metadata-device.ProgramCheckpointSlot` on the latest returned device
for each requested write. Forward the exact lower acknowledgement and error
and retain its physical state before returning.

The result carries the bank publisher's ordered receipt and the latest
lower NAND program receipt. A refusal before programming returns the original
device and a zero lower receipt. If a physical write takes effect and loses
its acknowledgement, return the advanced device so cold selection sees the
media that survived. The input device and unrelated blocks keep their exact
images.

## Evidence

Use real encoded versioned checkpoint fixtures in both bank orientations.
Compare physical marker and byte effects, predecessor lead wear, all valid
NAND cuts at fragment and authority positions, and cold selection before and
after authority programming. Use an independent expected raw block image to
check every unaffected block and the input device. Qualify protected read,
retirement, live-owner, malformed geometry, and already-used target refusals
with their exact first effect.

Verify both build lists, offline Go dependency resolution and vet, native
race, Linux/386 execution, Windows compilation, and 100,000 guided inputs.
Keep named controls for ignoring the returned physical device and inventing
acknowledgement after a lost authority acknowledgement. Give the package its
own README, changelog, capability manifest, and standard build recipes.

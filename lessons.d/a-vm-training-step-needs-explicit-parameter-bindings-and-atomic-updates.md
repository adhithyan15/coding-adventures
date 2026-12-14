---
category: Compiler / VM / language pipeline
---

# A VM training step needs explicit parameter bindings and atomic updates

When a graph edge is trainable, compile its stable parameter ID into the
module. Do not keep reading mutable graph metadata during execution or silently
reuse a forward-only edge-weight load. A training module needs an explicit
stateful runner and an inspectable sequence for forward, loss, backward,
gradient accumulation, and optimizer update.

For an update with multiple parameters, compute and validate every candidate
value in VM scratch state before returning a new parameter state. If a later
candidate overflows, the caller's original state must remain unchanged. Test
this with a finite first candidate and an overflowing later candidate; a
single early arithmetic failure does not prove all-or-nothing update behavior.

Keep continuation state detached from graph objects and caller-owned maps.
Bind snapshots to the compiled model identity and validate the complete
data-only artifact before creating restored state. Cursor fields validate
caller metadata only; they cannot prove which dataset sample was supplied.

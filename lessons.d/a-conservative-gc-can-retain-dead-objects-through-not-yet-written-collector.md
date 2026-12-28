---
category: Native extensions & FFI
---

# A conservative GC can retain dead objects through not-yet-written collector-frame locals

**What went wrong.** A precise native GC regression expected a returned helper's
two temporary string buffers to disappear. Under the explicitly unoptimized
Linux x86-64 profile it retained all three buffers. Integer stack-reuse calls
changed the outcome, but that alone did not locate a root.

**What established the mechanism.** An external debugger stopped retained native
images before marking, without placing new values on the managed process's
stack. The root inputs showed only the concatenated string in an exact slot.
The two literal handles appeared in the collector's conservative span, outside
its initialized register spill. Actual disassembly placed them in a collection
result slot written after the collection returns and an exception-cleanup slot
not written on the normal path. The stack-reuse comparison had no such literal
candidates. This located current retaining storage, not its earlier producers;
the collector and original assertion were preserved.

**Do differently.** Separate a root's current source address, the block it can
name, and the instruction that last produced the word. Inspect actual root
inputs and the linked image's stack layout before calling a count difference a
missing-root or liveness fix. An observer inside the collector can change the
very frame layout being investigated. Excluding collector frames needs a safe
entry snapshot of incoming live registers first: a compiled prologue may already
have saved those values into its own frame. Simply moving the scan start past
that storage can turn excess retention into a missed live root.

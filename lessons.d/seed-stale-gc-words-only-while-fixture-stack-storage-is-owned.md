---
category: Native extensions & FFI
---

# Seed stale GC words only while fixture stack storage is owned

When a native fixture needs to leave a stale pointer-shaped word in stack
memory, reserve a bounded region in the fixture's own live stack frame, fill it
while that region is allocated, and release it through the normal stack-pointer
adjustment before calling the collector. Do not write into an old frame after
return or into an outer caller's storage: those locations may still hold live
values or compiler-generated spills. Keep a live control root independently in
a register and check heap membership before dereferencing after collection.

This proves only the tested execution's retention behavior. It does not prove
that the seeded word was the sole cause, nor that every frame layout behaves the
same way.

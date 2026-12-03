---
category: Native extensions & FFI
---

# Objective-C weak slots should be scope-owned instead of borrowing stack addresses

`objc_initWeak` registers an address that the runtime may update when the
referenced object is deallocated. Passing a stack slot to a callback through
thread-local state is safe only while the slot is guaranteed to outlive every
callback and every early-return path. A test that returns before
`objc_destroyWeak` leaves both a live runtime registration and a dangling
thread-local pointer.

**Fix:** allocate the slot once and give libobjc its raw pointer. While the
weak registration is active, do not recreate Rust references to that memory:
the runtime can update it asynchronously. Clear any callback-visible pointer,
destroy the weak registration, and only then reconstruct and free the
allocation. Give each test a scope guard that resets callback TLS on success
and failure alike.

---
category: Native extensions & FFI
---

# Objective-C callback receivers need an explicit retain across reentrant teardown

An Objective-C selector call does not give the called method a new ownership
reference to its receiver. If a callback calls a foreign method that reenters
Rust and drops the link, the link can release its last strong reference to the
delegate before the outer callback resumes. Re-reading an ivar through that
receiver after the reentrant call then touches a deallocated object, even when
a local Rust `Rc` keeps the callback state alive.

**Fix:** at callback entry, retain the receiver and pair that +1 with a typed
`release` after the last registration lookup. Re-read the registered state
pointer after each reentrant foreign call; the local retain protects the
receiver, while a local `Rc` protects Rust state. These are separate ownership
obligations.

**Regression test:** a registered no-radio selector drops the link from a
synthetic `NSData.bytes` implementation. A zeroing weak observer sees the
delegate alive inside the resumed callback and sees it deallocated after the
selector returns, without a test-owned strong reference spanning dispatch.

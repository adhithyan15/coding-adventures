---
category: Native extensions & FFI
---

# Objective-C deallocation oracles must account for autorelease owners

A zeroing weak reference proves that an object is still alive, not which owner
keeps it alive. A test that creates an `NSArray` with the autoreleased
`arrayWithObject:` factory and then releases its explicit retain still leaves
the factory's autorelease-pool reference alive. Checking the element's weak
reference before that pool drains reports a false leak.

**Fix:** use an owned `alloc`/`init` container or drain a dedicated inner pool
before checking deallocation. List every strong owner in the test so the weak
oracle measures the resource path under test.

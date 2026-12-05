---
category: Testing & coverage
---

# Zero-frame audio tests can pass null sample storage

The C and C++ DAW EQ tests cast the result of `malloc(0)` to `double *`.
GCC rejected that allocation under `-Werror=alloc-size`, even though
the tests supplied zero frames. `malloc(0)` can also return null on
conforming implementations.

When the zero-frame API accepts absent sample storage, use a null
sample pointer and a valid array of channel pointers. An accidental
sample read still fails the test under sanitizers. Keep the separate
one-frame and three-frame tests backed by exactly sized allocations.

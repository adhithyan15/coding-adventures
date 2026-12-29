## Unreleased: an entry-point net, and inspect under one lock

- `shared::enter` is the net for a native extension's entry points: it trips
  the panic probe under the entry's name and turns a panic into
  `native_panic: <entry> panicked: <escaped text>`.
- `Shared::inspect` checks that a value is held and asks it under one lock, so
  a `close` on another thread cannot turn "nothing held" into an error.
- `Shared::with` documents that it is not reentrant.

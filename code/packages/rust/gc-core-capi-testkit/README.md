# gc-core-capi-testkit

This development-only crate injects a failure at a chosen call to a native GC
adapter. The adapter supplies its typed error and a closure for the real
operation. A call with `SeamId::StackBounds`, `StackBoundsError::Unavailable`,
and `|| source.current_thread_stack()`
returns the configured error on the selected attempt and delegates otherwise.

The native GC tests use the same plan for stack bounds and frame decoding.

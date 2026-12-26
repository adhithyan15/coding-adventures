### Tested — every emitter refuses another component's layout (#23592)

`tests/emitter_name_mismatch.rs` runs all 25 entry points of the nine backends
on a `Card` interface with an `Other` layout, on near misses and on hostile
names, and checks that its table names every `mosaic-emit-*` crate linked here.


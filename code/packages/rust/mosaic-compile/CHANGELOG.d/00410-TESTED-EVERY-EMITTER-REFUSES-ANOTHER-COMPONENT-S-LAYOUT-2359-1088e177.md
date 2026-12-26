### Tested — every emitter refuses another component's layout (#23592)

`tests/emitter_name_mismatch.rs` runs all 25 entry points of the nine backends
on a `Card` interface with an `Other` layout, on near misses and on hostile
names, and checks that its table names every `mosaic-emit-*` crate linked here.
It also runs look-alike pairs (a Cyrillic letter, filler characters, names that
differ only past the cut) through every entry point, and scans each emitter's
sources so that a new `pub fn` taking both IRs must join the table.


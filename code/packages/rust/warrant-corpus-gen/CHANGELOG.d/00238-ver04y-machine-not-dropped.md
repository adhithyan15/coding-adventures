# A `machine` / `refines` declaration is refused, not dropped (VER04y slice 2 review)

`lower.rs` used to ignore the two new `Declaration` variants in its first pass. It now
refuses them with `Beyond::Machine` (name `machine`), so a hand-built AST that slips past
the lane gate is an error, never a silently shorter corpus. Test:
`tests/machine_refused.rs`.

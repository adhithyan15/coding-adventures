# Board VM verification checkpoint

This standalone Cargo workspace is for host-side proofs. The firmware
builds have no dependency on it. The firmware and benchmark image pin is
`c9d7bd085491d28f6e98a4d463d69e01db0f0050`.

Run these commands from this directory with Kani 0.69.0.

```sh
cargo kani --harness growing_loop_is_rejected
cargo kani --harness mutation_text_order_accepts_growing_loop
```

The first harness checks rejection of `PUSH_TRUE; JUMP -3` at a declared
depth limit of one. The second command is an expected failure at the
assertion about the legacy text-order rule. It checks that executing the
backward edge again needs a second stack slot.

The two broader harnesses are useful starting points for further work.
The wire harness invokes the production parser and validator over up to 24
arbitrary bytes with a symbolic capability set. The path harness checks a
separate execution model with the production opcode decoder and stack
effects. It explores both outcomes of each branch and models the end of
the code as a terminal position. Its current bounds are eight code bytes
and five executed instructions.

```sh
cargo kani -Z unstable-options --harness symbolic_wire_admission_is_safe \
  --harness-timeout 180s
cargo kani -Z unstable-options --harness admitted_paths_stay_on_boundaries_and_within_stack \
  --harness-timeout 180s
```

Both broader checks were stopped before a solver verdict at this
checkpoint. The path model has yet to be checked against actual runtime
execution. The depth and boundary windows, Fast-Form image checker and
exit guard, and the cross-tier Z3 comparison remain to be verified.

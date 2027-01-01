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

The wire harness runs the production parser and validator on up to 16
arbitrary bytes. The compositional runs separately check that parsing up
to 24 arbitrary bytes is safe and that validation is safe on parsed
modules with at most six total code and constant bytes. The second run
enables all registered capabilities. Disabling a capability can only
make validation return earlier.

The path harness predecodes up to six arbitrary code bytes using the
production decoder, then checks both outcomes of conditional branches
for up to five instructions. The end of the code is a terminal position.
The path model still needs comparison with actual runtime execution.

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_DEV_OVERFLOW_CHECKS=true \
  cargo kani -Z unstable-options --harness wire_parser_safety \
  --harness validation_safety_after_wire_parse \
  --harness admitted_paths_stay_on_boundaries_and_within_stack \
  --harness-timeout 180s --no-assertion-reach-checks
```

The wire parser check passed. Broader validation, the depth and boundary
windows, Fast-Form, and the cross-tier Z3 comparison remain open.

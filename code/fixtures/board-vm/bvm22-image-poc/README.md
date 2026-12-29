# BVM22a proof of concept: feature slots and images

A small, compiled model of the design in
[BVM22a](../../../specs/BVM22a-feature-slots-and-images.md): four features
(GPIO, time, PWM, stored programs), the sealed slot types, the `Image` trait,
`features!`, and a runtime whose dispatch arms take witnesses. The rules
among feature bits are checked at build time where an image's set is made, so
neither the runtime nor the device can be built for an image that breaks one.

It is evidence for a design, not part of the Board VM. BVM22 step 3.2 builds
the real thing in `board-vm-runtime` and deletes this directory.

| File | What it holds |
| --- | --- |
| `src/lib.rs` | The model: traits, slots, `features!`, runtime, device, and the compile-fail cases as documentation tests |
| `src/uno_shape.rs` | A port shaped like the Uno R4's: a variant type, a backend type, feature traits implemented by the port |
| `src/handwritten.rs` | The same dispatch written by hand with ordinary trait bounds, to compare against |
| `tests/images.rs` | Images declared from another crate, P4 over all 65,536 call ids, fault injection, image facts, and the source check that no arm reaches the HAL except through a witness |
| `p8.sh` | Links four bare-metal images on two ARM targets and compares witnessed against hand-written |
| `p8_real_runtime.sh` | Copies the real `board-vm-runtime`, adds a constant feature test to every arm of one copy, and compares the images |
| `p8_xtensa.sh` | Both comparisons as ESP32 (Xtensa LX6) assembly, unlinked |

No board, serial port or USB device is used.

```sh
cargo +1.100.0 test --offline --locked
./p8.sh
./p8_real_runtime.sh /tmp/bvm22a-work     # a directory that does not exist yet
./p8_xtensa.sh /tmp/bvm22a-work           # needs the bvm-esp toolchain
```

`p8.sh` fails if the two forms differ in anything but one known spelling of a
compare, or if an image keeps hardware code for a feature it does not list.
The other two scripts print their comparisons and judge nothing. What the
numbers do and do not show is in BVM22a, under "Evidence".

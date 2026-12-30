# brick-models

The independent reference models of the brick kit (ING05 2.7, slice K3).

A brick (a ripple adder, later a counter, a register file) is checked against a *model*: a short,
obviously-correct statement of what the brick must compute. If the model were written by
importing the builder that produces the netlist, a bug in the builder would be copied into the
model and the check would agree with itself. This crate is therefore kept apart on purpose:

- it depends on `hw-proof` only (the `Spec` trait and the bit-vector domain), never on a builder
  crate (`hnl-builder`, `hnl-bricks-*`, ...);
- no model source mentions a builder name (checked by `brick-proofs conform`, reason
  `model-imports-builder`);
- the crate has no other crate root: `lib.rs` is a fixed three-line text, the manifest has no `[lib]`,
  `[[bin]]` or `build`, and `src/` holds only `lib.rs`, `capabilities.rs` and `models/`
  (`model-crate-layout`); no macros in a model file;
- the file list of `src/models/` equals the set of models imported by the proofs program
  (`model-files`), and each listed file is compared byte for byte with the file on disk
  (`model-files-mismatch`). A model file may not use `#[path]`, `include!`, `extern crate`, `mod x;`,
  or a glob or aliased `crate`/`super` import (`model-imports-hidden`); the one `include_str!` it may
  have is of its own file name, which is how `FILES` is made.

## Layout

```
src/models/mod.rs            generated index, one `pub mod` per file (merge=union)
src/models/gpio.rs           GpioModel { p, fault }, native(p), PortFile, GpioRst, FILES
src/models/input_sync.rs     SyncModel { p, fault }, native(p), delayed (closed form), SyncRst, FILES
src/models/port_latch.rs     LatchModel { p, fault }, native(p), LatchCell, LatchRst, FILES
src/models/read_reg.rs       ReadRegModel { p, fault }, native(p), ReadRegCell, ReadRegRst, FILES
src/models/rom_image.rs      RomImageModel (new/wrong), native(rom), Fault, FILES (imports rom_model)
src/models/rom_model.rs      RomModel: the image as a function, the model of the rom-cut
src/models/ripple_adder.rs   AdderModel { w, fault }, native(w), FILES
src/models/full_adder.rs     FullAdderModel { fault }, native(), FILES
src/models/incrementer.rs    IncrementerModel { w, fault }, native(w), FILES
src/models/decrementer.rs    DecrementerModel { w, fault }, native(w), FILES
src/models/subtractor.rs     SubtractorModel { w, fault }, native(w), FILES
src/models/equal.rs          EqualModel { w, fault }, native(w), FILES
src/models/is_zero.rs        IsZeroModel { w, fault }, native(w), FILES
src/models/mux_tree.rs       MuxModel { n, w, fault }, native(n, w), select_bits, FILES
src/models/decoder.rs        DecoderModel { bits, fault }, native(bits), FILES
src/models/vga_timing.rs     VgaModel { p, fault }, native(p), machine_*, frame_pins, check_sequence, FILES
```

`AdderModel` states `sum = a + b + cin` in `w + 1` bits through a form that differs from the
builder's carry chain (`a - (0 - b) + cin`), so the SAT miter does not collapse. `Fault` selects
the two named sabotages (`CarryInInverted`, `CarryOutDropped`) used as engine controls.

## Quality gates

`cargo test`, `cargo clippy -D warnings`, `cargo doc -D warnings`, the capability analyzer
(`--dir`, `--check-module`, `--verify-cert effect_certificate.json`) and tarpaulin at 95%.
Evidence labels used by the receipts: tested, exhaustive, checked.

`vga_timing` has two independent oracles besides the `BvDomain` model: a state machine of `if` chains
(`machine_pins`, `machine_next`) and a counter-free closed form (`frame_pins`, `shape`).
`check_sequence` runs the machine for two frames against the closed form (part 2 of the ING05 2.10
pattern).  `Fault` selects the six named model sabotages.

The combinational models (B1a) each state the block in a form that is not the builder's: an adder as a
subtraction chain, an incrementer as `a - (0 - cin)` in one more bit, a decrementer and subtractor by direct
subtraction and an unsigned comparison, an equality as "the difference is zero", a zero detect as
`a < 1`, a multiplexer as a chain of "is the select number i?" tests, a decoder as "the select number is below i + 1 and not below i" per output.  Each has two named `Fault` variants that the engine must reject.

The three port models (B4) have three views each: the `BvDomain` form, a plain-integer form, and a
behavioural oracle (`LatchCell`, `delayed`, `PortFile`).

`rom_model` (B2) is the model of the `rom-cut` contract (`brick-proofs/contracts/rom-cut.md`): an
image read as a function, 0 past its end.  `rom_image` checks the gate ROM against it in a second
style (one comparator per word).

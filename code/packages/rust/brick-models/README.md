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
src/models/cbus4.rs          MonitorModel { p, fault }, native(p), MonitorRst, FILES
src/models/clock_enable_div.rs  DivModel, native(p), DivOracle, closed_tick, DivRst, DivInRange, FILES
src/models/gpio.rs           GpioModel { p, fault }, native(p), PortFile, GpioRst, FILES
src/models/mmio_decoder.rs   re-export of table_decode for mmio-decoder, FILES
src/models/port_decoder.rs   re-export of table_decode for port-decoder, FILES
src/models/table_decode.rs   DecodeTable, DecodeModel { table, property, fault }, native(table), FILES
src/models/input_sync.rs     SyncModel { p, fault }, native(p), delayed (closed form), SyncRst, FILES
src/models/port_latch.rs     LatchModel { p, fault }, native(p), LatchCell, LatchRst, FILES
src/models/read_reg.rs       ReadRegModel { p, fault }, native(p), ReadRegCell, ReadRegRst, FILES
src/models/reset_sync.rs     ResetModel { p, fault }, native(p), released (closed form), ResetRst, FILES
src/models/rom_image.rs      RomImageModel (new/wrong), native(rom), Fault, FILES (imports rom_model)
src/models/rom_model.rs      RomModel: the image as a function, the model of the rom-cut
src/models/ripple_adder.rs   AdderModel { w, fault }, native(w), FILES
src/models/timer.rs          TimerModel { p, fault }, native(p), TimerOracle, closed_count, TimerRst, FILES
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

The three port models (B4) have three views each: the `BvDomain` form, a plain-integer form, and a
behavioural oracle (`LatchCell`, `delayed`, `PortFile`).

`rom_model` (B2) is the model of the `rom-cut` contract (`brick-proofs/contracts/rom-cut.md`): an
image read as a function, 0 past its end.  `rom_image` checks the gate ROM against it in a second
style (one comparator per word).

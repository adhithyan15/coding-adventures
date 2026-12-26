# ingotg1-warrant

GPU00 slice **G1-12**: the Ingot-G1 per-lane datapath as a Warrant `machine` (VER04y), checked
equal to the Rust `BvDomain` lane model.

## Where it fits

```text
   GPU00 sections 2.3, 2.4
        |                                   |
        v                                   v
   warrant/ingotg1-lane.warrant        ingotg1-isa (array_step)  <---- ingotg1-netlist tests
        |                                   |
        +------------- this crate ----------+
                  one miter, DRAT, receipts/machine.txt
```

The document describes **one lane**: state `r0..r3 moff c d done` (46 bits), input
`byte g y f t lane_id` (36 bits), `step` and `init`. The array is four copies with
`lane_id = 0..3` (GPU00 7.3 explains why one lane is enough).

## What is checked

| row (`gate/ingotg1/isa-model/warrant-lane/...`) | statement | rung |
|---|---|---|
| `init` | every initial state of the machine is the model's reset image (all flops zero) | `checked` |
| `refine` | for every state and input, one step of the machine equals one step of the model | `checked` |

Both are DRAT certificates replayed by `drat-check`, produced by the `hw-proof` refine driver over
a `TransitionSystem` lowered from the document. The model side is `ingotg1_isa::array_step` on a
copy of the lane in all four positions, selected by `lane_id`, so `X = 4*g + lane_id` is checked
against the model's own wiring.

Sabotage controls (`src/sabotage.rs`): eight wrong copies of `step` and one of `init`. Each must be
found SAT, and `tests/sabotage.rs` replays each counterexample: at that state and input the
interpreter on the wrong document disagrees with the Rust model, and on the committed document
agrees.

## What is NOT claimed: P9 is pending

GPU00 P9 says the **netlist** `ig1_lane` refines this machine. No netlist is read here.

* In Warrant v1 the `impl` of a `refines` claim must be a `machine`; `impl netlist` is reserved
  until #20812 (a test pins this refusal, W0816).
* VER04y slices 4 (evaluating machines), 5 (blasting records) and 6b (`warrant-machine`,
  `discharge`) are not built. This crate does the small part of 6b it needs.
* A `hw-proof` netlist `refine` claim needs a netlist with a reset pin, at least one `Inv` and one
  `Boundary` conjunct, and the lane cut of the real chip, which is slice G1-09 (not merged when
  this was written).

The `refine` row above has that name because the driver calls it that. It is an equality of two
models. `checked` rests on the encoder, the lowering and the checker (VER04y 7.6).

## Usage

```sh
cargo test -p ingotg1-warrant
cargo run --release -p ingotg1-warrant -- check   # regenerate and compare the receipt
cargo run --release -p ingotg1-warrant -- gen > ingotg1-warrant/receipts/machine.txt
```

## Reading the document with other tools

The Warrant interpreter refuses a document that holds a `machine` declaration (W0815, until
VER04y slice 4), and `warrant-bitblast` lowers only scalar models. So the document writes one
scalar model per next-state field, and `src/document.rs` reads the record-level wiring from the
syntax tree, accepting nothing but `LaneState(model(s.field, .., e.field), ..)`.

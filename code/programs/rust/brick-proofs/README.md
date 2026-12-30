# brick-proofs

The proofs program of the brick kit (ING05, slice K3): `gen`, `check`, `conform`,
`conform --chip` and `index`, plus the registered bricks, one source file each in `src/bricks/`:

| brick | registered sets (role) | rows per set |
|---|---|---|
| `full-adder` | `form=instance` (real; declares no size parameter, so no twin) | `miter`, `exhaustive` |
| `ripple-adder` | `width=4` (real), `width=8` (real), `width=2` (twin) | `miter`, `exhaustive` |
| `incrementer` | `width=8` (real), `width=2` (twin) | `miter`, `exhaustive` |
| `decrementer` | `width=8` (real), `width=2` (twin) | `miter`, `exhaustive` |
| `subtractor` | `width=8` (real), `width=2` (twin) | `miter`, `exhaustive` |
| `equal` | `width=8` (real), `width=5` (twin) | `miter`, `exhaustive` |
| `is-zero` | `width=8` (real), `width=5` (twin) | `miter`, `exhaustive` |
| `mux-tree` | `n=8;w=4` (real, 35 input bits: `miter` only), `n=4;w=2` (twin) | `miter` (+ `exhaustive` for the twin) |
| `decoder` | `bits=4` (real), `bits=2` (twin) | `miter`, `exhaustive` |
| `vga-timing` | one real 640x480 instance and three enumerable twins (`6 x 3`, `5 x 5`, `8 x 5`) | see below |

The nine combinational bricks are the retro-claims of slice B1a (#21576): the **instance form** only
(the module a chip gets from `*_inst`), with no change to how any chip calls the inline functions, so
every Ingot-4 receipt is byte-identical.  Their independent models are in `brick-models`.  `mux-tree`
registers powers of two only: for other `n` the builder's documented "clamp to the last input" is not
what the tree does (for `n = 6` select 6 picks input 4), so no claim is made there.  `full-adder` has no
size, so it declares so (`BrickProof::no_size_parameter`) and registers one real set that is itself
enumerated in full; conform row 6 accepts that instead of a twin (a renamed copy would be a second claim
about one circuit).  The `equal` and `is-zero` twins are width 5, so they take the same chunked path through
the builder as the real width 8.

`vga-timing` (B14) is the sequential brick whose time-dependent pattern (ING05 2.10) is reported by
`conform` as row 6b with the rung of each part (`tested`, `exhaustive`, `checked`) and the weakest. Part 2's `exhaustive` is
over its stated domain only: the 11,664-set grid (totals up to 9) plus the registered sets.

## The port bricks (B4)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `port-latch` | `readback=1;width=4` | `width=3` | `reset`, `miter`, `exhaustive` | write enable inverted, reset missing, readback returns input |
| `input-sync` | `width=4` | `width=3` | the same | reset missing, one stage, pin direct |
| `gpio` | `dir=1;width=4`, `width=3` | `width=2` | the same; no `exhaustive` for `width=4` (29 free bits) | write enable inverted, reset missing, readback returns pin, direction inverted, pin direct |

`input-sync` and `gpio` also run the structural lint `check_synchronised_input` inside `prove`.
The `intel4004-simulator` `WRR`/`RDR`/`WMP` replay is a test (`tests/test_ports_4004.rs`), `tested`.
The `input-sync` miter is `trivial-miter` (VER18 6.6): the block is wiring and registers, so any
faithful model hashes to the netlist's own nodes. The brick declares it (`collapsed_miter_reason`,
required of every brick, `None` elsewhere) and `conform` row 6c holds the declaration to account:
an undeclared or stale collapse is `miter-collapsed`. A declaring set must have no combinational
cell, every set needs an `exhaustive` row checked against the native function and a sweep enumerated
in full with no survivor and no equivalent mutant, every wiring sabotage (single rewirings and
swaps, reset and set pins included, made by `conform`) must be rejected by a functional claim, and
the contract's Evidence section says `trivial-miter` exactly then. With no cell the sweep is flop
and reset edits only and says nothing about wiring.

## The ROM bricks (B2)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `rom-image` | `addr_w=8;data_w=8` | `addr_w=3;data_w=4` | `miter`, `exhaustive` (every address) | one word changed, top address bit ignored, unlisted word reads 1 |
| `read-reg` | `width=8` | `width=3` | `reset`, `miter`, `exhaustive` | enable ignored, reset missing, read-through |

The `rom-image` params hold the image digest (`image=sha256:...`) and the module name its first 12
hex digits, so only the images written in `src/bricks/rom_image.rs` can be built here.
"Captures one clock late" needs one more flip-flop than `read-reg` has, so it is a netlist mutant
in `tests/test_rom.rs`, caught by co-simulation (`tested`).  The real ROM netlist also has an
external vote against a `case` table of its image (`../hnl-verilog-votes`; Yosys 0.33, Icarus 12.0,
Verilator 5.020); `conform` row 8 is still `pending (K5)`.

`contracts/rom-cut.md` is not a brick's contract: it is the one definition of the ROM **cut** (an
attached memory), with its assumption id and model, and it has no rung.

## Commands

```
cargo run -- gen                 write receipts/<brick>.txt and brick-versions.lock
cargo run -- check               regenerate every receipt, fail on any byte of difference
cargo run -- conform [--brick NAME] [--versions-base FILE | --versions-base-git REF]
                       [--require-versions-base]
                                 the conformance rows below, per brick
cargo run -- conform --chip LOCK check a chip's lock against the registered bricks
cargo run -- index [--check]     (re)write or compare the generated mod.rs indexes
```

Exit codes: 0 pass, 1 finding, 2 refusal (malformed argument, lock, path or brick directory;
never a panic).

## conform: one distinct, named reason per row

`registration`, `module-name`, `params-accepted`, `model-imports-builder`, `model-imports-hidden`,
`model-files-mismatch`, `model-in-brick`, `manifest-edge`, `model-files`, `spec-digest`, `contract-missing`, `contract-incomplete`, `contract-not-pending`,
`prove-failed`, `obligation-missing`, `registry-mismatch`, `control-missing`, `sabotage-accepted`,
`sabotage-not-run`, `sweep-survivor`, `sweep-not-run`, `sweep-constrained-equivalent`, `sweep-not-enumerated`, `no-real-instance`, `no-twin`, `parameterless-shape`, `twin-not-enumerated`, `miter-collapsed`, `receipt-missing`, `receipt-stale`,
`lock-not-pinned`, `lock-transition`, `lock-stale`, `index-stale`, `netlist-not-built`,
`model-crate-layout`, `exhaustive-not-full`. Row 5c (the K4 sweep) runs on every registered instance, real and twin:
every single-cell mutant must be killed by the brick's claims (the miters and the reset, invariant and
bmc claims alike) or be equivalent to the original (DRAT certificate). An equivalent only under the
claims' own `Env`/`Inv` means the claims are narrower than the design: it fails
(`sweep-constrained-equivalent`) unless the brick answers the required `constrained_equivalents(params)`
hook with an expected count and a reason (a different observed count, or a stale statement, fails). A twin must be enumerated in full (`sweep-not-enumerated`). The kill count and score
by catalogue name are printed as notes. The named design sabotage (5d), the K5 votes and the repository gates are
printed as `pending`, never as a pass. `--chip` reasons: `lock-malformed`, `not-registered`,
`module-missing`, `module-changed`, `receipt-unavailable`, `claim-not-current`, `declared-mismatch`,
`brick-not-validated`.

The five planted defects (model imports the builder, control missing, contract missing, lock not
pinned, required obligation missing) are tests in `tests/test_conform.rs`; each asserts its own
reason, and nothing else fires.

## Adding a brick

Add `src/bricks/<name>.rs` (a `BrickProof`) and `brick-models/src/models/<name>.rs`, then run
`cargo run -- index`. The two `mod.rs` indexes are generated, sorted, and marked `merge=union`
in `.gitattributes`, so two branches adding different bricks merge without a conflict
(`tests/test_merge.rs` runs a real git merge). A build script was rejected: the capability
analyzer fails closed on `include!` and `#[path]`.

## Quality gates

fmt, clippy `-D warnings`, `cargo test`, `index --check`, `check`, `conform`, and the capability
analyzer. Evidence labels: tested, exhaustive, checked.

## The bump rule

`conform --versions-base-git origin/main` reads `brick-versions.lock` at the merge base of
`origin/main` and `HEAD` with `git` itself, and enforces the bump rule against it. When git cannot
say (the ref is not fetched, a shallow history, the file is not on main yet) it prints `pending`
and why; it never prints a pass for what it did not check. The BUILD line is the same on Unix and
Windows. CI shards check out with depth 1 and no `origin/main`, so there the rule is `pending` and
enforced nowhere; it is enforced only where a merge base exists. `--require-versions-base` turns a
`pending` rule into `FAIL bump-rule-undecided` (exit 1); it is deliberately not in the BUILD line.
When `HEAD` is already in the base it prints `pending: base equals head`.

## Threat model

`conform` guards against honest mistakes, drift and the obvious ways around the rules. It is not a
defence against an author who sets out to deceive it (that author can edit `conform`); code review
is the backstop. It refuses constructs it cannot see through (macros, `#[path]`, `include*`, TOML
escapes) instead of interpreting them, and every binding it reports is an equality it computed
itself: the model files against the disk, the proved netlist against `build()`'s module digest, the
receipt against the regenerated one.

## What conform trusts

Not the brick's own word. The model text a brick lists is compared byte for byte with
`brick-models/src/models/<name>.rs` on disk; the brick's builder file is scanned for a model
defined next to it (token allow-list: no `Spec`, `Pred`, closures for `with_native`, macros, `mod`;
every `use` and inline path starts at an allowed root, so a model in a sibling module of this crate
is refused; this crate's `src/` holds only the known modules); the
`brick-models` crate layout (fixed `lib.rs`, no `[lib]`/`build`, only `capabilities.rs` and `models/`);
the digest of the netlist the claims were proved on against `build()`; a sabotage counts only if the engine answers it with a counterexample for
every parameter set. Row 5a (every row carries an engine control) is vacuous through `conform`
today, because the engine writes the control itself; it is tested on altered text.

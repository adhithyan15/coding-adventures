# brick-proofs

The proofs program of the brick kit (ING05, slice K3): `gen`, `check`, `conform`,
`conform --chip` and `index`, plus the worked brick `ripple-adder` (`width=4` real instance,
`width=2` twin) and the sequential brick `vga-timing` (B14: one real 640x480 instance and three
enumerable twins, `6 x 3`, `5 x 5` and `8 x 5`), whose time-dependent pattern (ING05 2.10) is reported by
`conform` as row 6b with the rung of each part (`tested`, `exhaustive`, `checked`) and the weakest. Part 2's `exhaustive` is
over its stated domain only: the 11,664-set grid (totals up to 9) plus the registered sets.

## The port bricks (B4)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `port-latch` | `readback=1;width=4` | `width=3` | `reset`, `miter`, `exhaustive` | write enable inverted, reset missing, readback returns input |
| `input-sync` | `width=4` | `width=3` | the same | reset missing, one stage, pin direct |
| `gpio` | `dir=1;width=4` | `width=3` | the same; no `exhaustive` for the real set (29 free bits) | write enable inverted, reset missing, readback returns pin, direction inverted, pin direct |

`input-sync` and `gpio` also run the structural lint `check_synchronised_input` inside `prove`.
The `intel4004-simulator` `WRR`/`RDR`/`WMP` replay is a test (`tests/test_ports_4004.rs`), `tested`.
The `input-sync` miter is trivial after structural hashing (the model and the netlist are the same
delay line), so its evidence rests on the enumeration against the plain-integer form.

## The address decoders (B5)

| brick | real | twin | claims | model sabotage |
|---|---|---|---|---|
| `port-decoder` | `addr_w=8`, 6 ports | `addr_w=3`, 3 ports | exact, `disjoint`, `hit`; each `miter` and `exhaustive` | range end short, enable ignored, `hit` misses a line, shared decode |
| `mmio-decoder` | `addr_w=16`, 5 ranges | `addr_w=4`, 3 ranges | the same | the same |

Every address is enumerated in all four sets.  The `disjoint` and `hit` claims are equivalences
with a model that has the property by construction.  No Verilog vote yet.

## The reset synchroniser (B9)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `reset-sync` | `stages=3` | `stages=2` | `reset`, `miter`, `exhaustive` | release asynchronous, stage short, polarity inverted, assert synchronous, reset missing |

The structural lint `check_reset_synchroniser` runs inside `prove`.  An assert that misses a middle
flop is equal to the right netlist in whole clocks, so only the lint rejects it.  Nothing here is a
statement about metastability.

## The bus monitor (B-cbus)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `cbus4` | `banks=4;data_w=4` (the bus of ING04 5.2) | `banks=2;data_w=1` | `reset`, `miter`; twin `exhaustive` | `opa` decoded during `SRC`, `exec` ignored, `RDR` not a read, `cm_rom` allowed during `SRC`, reset missing, not sticky |

The claim is about the monitor netlist.  The replay of the 4004 simulator's bus traffic and the
planted slaves that it rejects are tests of `hnl-bricks-bus` (`tested`).  Netlist sabotage is in
`tests/test_cbus4.rs`; the real instance has an external vote (`../hnl-verilog-votes`).

## The timing bricks (B6)

| brick | real | twin | rows | model sabotage |
|---|---|---|---|---|
| `timer` | `cnt_w=8;pre_w=4` (compare, reload) | `cnt_w=3;pre_w=2` | `reset`, `miter`; twin `exhaustive` | terminal off by one, flag not sticky, prescaler early, clear beats set, write and increment, enable ignored, reload missing, stops instead of wrapping, reset not zero |
| `clock-enable-div` | `div_w=16` | `div_w=4` | `reset`, `inv/base`, `inv/step`, `step/miter`, `miter`; twin also `step/exhaustive` (exhaustive over the invariant-restricted domain), `exhaustive` | period one too long, pulse two wide, zero ticks, reload missing, reset not zero |

Both are time-dependent (ING05 2.10): `conform` runs part 2 (the spec machine alone against
arithmetic, `exhaustive` over the stated domain) and part 3 (the netlist from reset against a
second written model, `tested`).  The weakest of the three is `tested`.  The timer has no
invariant: every state is legal.  Netlist mutants are in `tests/test_timing.rs`.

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
`sabotage-not-run`,`no-real-instance`, `no-twin`, `twin-not-enumerated`, `receipt-missing`, `receipt-stale`,
`lock-not-pinned`, `lock-transition`, `lock-stale`, `index-stale`, `netlist-not-built`,
`model-crate-layout`, `exhaustive-not-full`. The K4 sweep, K4 named sabotage and K5 votes are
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

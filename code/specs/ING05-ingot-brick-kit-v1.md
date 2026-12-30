# ING05 - Ingot brick kit v1: reusable, validated hardware bricks

**Status:** Draft for owner review. Specification only: no implementation code
comes with this document. The section 8 owner questions were answered on
2026-12-15 with "Accept all defaults".
**Depends on (read first):** [ING00](ING00-ingot-cpu-family.md) (the chip
contract, gates G1-G7 and G-sec, section 9.3 "the kit never depends on a chip"),
[ING01](ING01-ingot-scaling-roadmap.md) (section 4 defines what a brick is and
sections 3 and 5 name the first consumers), [VER18](VER18-hardware-proofs.md)
(receipts, rungs, citation closure), [VER04w](VER04w-warrant-bits.md) (Warrant
`Bits<N>`, the language for brick contracts), [PF46](PF46-ingot-4-cpu.md) and
[PF46d](PF46d-ingot-4-top-level.md) (Ingot-4, the worked example).
**Sibling documents (not edited here):** ING04 (the Ingot-4X chip), GPU00 (the
Ingot-G1 GPU) and the future **ING06** (the Level 2 bus adapter). **ING05 owns
every brick slice and the receipt format**; ING04 section 13.2 and GPU00 slices
S1 and S2 are pointers to the slice ids of section 7. Ownership and the
reconciled names are in section 10.
**Tracking:** GitHub issues (epic #20816). This file says *what* and *why* and
carries no status table; each slice of section 7 becomes an issue when started.
**Vocabulary rule:** rungs are `tested`, `bounded(N)`, `exhaustive`, `checked`
(VER18 section 2.4). The word `proved` is never used for our evidence.

---

## 0. The one-paragraph version

ING01 section 4 says a chip should be "a short list of bricks, a decode table
and a golden corpus". Today that is only half true. Ingot-4 has good blocks
(ALU, decoder, PC, stack, register file) with good proofs, but the proofs are
filed under the *chip* (`gate/ingot4/...`), so no second chip can cite them;
the small generators in `hnl-builder::datapath` have no claims of their own;
there is no receipt that names a brick and its parameters; and nothing checks
that a chip's instance of a block is the netlist that was checked. This document
closes those gaps in three moves. First, it defines **"well validated"** as a
list of mechanical checks (section 2), centred on a *brick claim*: a receipt
keyed by `(name, version, params, netlist hash)` that a chip cites through a
committed lock file and a `check` binary re-verifies. Second, it decides the
**crate layout** (section 3): `hnl-builder` slimmed to the netlist builder, whole files moved to
family crates above it, a separate model crate, one proofs program, and a
hash-identical migration that leaves every existing Ingot-4 receipt
byte-for-byte unchanged. Third, it states what v1 can and cannot do (claims are monolithic per
module; only instance-form bricks are citable; substitution is a separate engine
slice). Fourth, it lists the
**v1 catalogue** (section 4) and a **slice plan** (section 7), ordered so that
the bricks shared by Ingot-4X's memory chips, the two microcontrollers
(Ingot-4M and Ingot-8M), Ingot-8 and the GPU come first.

```
  chip crates (data + wiring)          ingot4-netlist  ingot4x-netlist  ingot8-netlist  ingot-g1 ...
        |  cite by lock file                    \            |                /
        v                                        v           v               v
  brick family crates (builders)       hnl-bricks-comb  -mem  -io  -bus        (kit, no chip names)
        |                                        ^
        v                                        | independent, never imports builders
  hnl-builder (netlist DSL)  <--  brick-models (reference models over BvDomain)
        |                                        |
        v                                        v
  gate-netlist-format                      hw-proof (engine)  --> brick-proofs (program: gen / check)
```

---

## 1. What exists today (audit)

All paths are relative to `code/`. Facts below were read from the tree at the
commit this branch is based on, not from earlier specs.

### 1.1 The kit, crate by crate

| Crate | What it is | What a brick needs from it |
|---|---|---|
| `packages/rust/gate-netlist-format` | Netlist types, cells, hierarchy, `flatten` | The data a builder emits |
| `packages/rust/hnl-builder` | `NetlistBuilder` (`builder.rs`) and `datapath/` (`arith.rs` 404 lines, `select.rs` 196, `seq.rs` 559). Depends only on `gate-netlist-format` | The home of the builders. No proof dependency (correct direction) |
| `packages/rust/hardware-vm` | HNL simulator (`eval.rs`, `hnl.rs`) | The concrete simulator for lock-step and replay |
| `packages/rust/hnl-flat`, `hnl-aig` | Flat form with per-module SHA (`hnlf-sha256`), AIG with flop cut | `module-sha`: the hash that already binds a claim to a netlist |
| `packages/rust/hw-proof` | The engine: `Claim` (`comb`, `step`, `reset`, `invariant`, `bmc`, `refine`), `BvDomain`, `enumerate`, `miter` + `cdcl-sat` + `drat-check`, `mutate` catalogue, `receipt` (`gen`, `check`, `closure`, `cites`) | Everything except the *brick* notion: ids are `gate/<chip>/...`, citation is within one job list |
| `packages/rust/hnl-verilog` | HNL to Verilog writer, golden files for Ingot-4 tops | Verilog emission |
| `programs/rust/hnl-verilog-votes` | `gen`/`record` (local, needs Yosys, Icarus, Verilator) and `check` (CI, no tools); 22-design corpus, `results/*.json` | The external votes |
| `packages/rust/cpu-lockstep` | `Oracle` trait, runner, mutation, adapters for `intel4004-simulator` and `intel4004-gatelevel` | Oracle adapters (CPU-level, not brick-level) |
| `packages/rust/ingot4-isa`, `ingot4-oracles`, `programs/rust/ingot4-golden` | Warrant-shaped ISA machine, netlist oracle and single-cell mutants, golden corpus | Chip-level, reused by chips, not bricks |
| `programs/rust/ingot4-proofs` | The chip proofs program: `*_spec.rs` per block, `blocks.rs`, `receipts/blocks.txt` and `cpu.txt`, `evidence/hw-claims.json`, `gen`/`check`/`gen-evidence`/`check-evidence` | The pattern every brick proof follows |
| `packages/rust/ca-assurance-report` | Reads receipts independently (`hardware_receipts.rs`), computes rungs, weakness matrix | The consumer of brick rows |
| `assumptions/` | VER13 catalogue, `evidence-kinds.json`, proposed Ingot ids (`ingot4-ids.proposed.json`) | Id and assumption vocabulary |
| `packages/rust/block-ram`, `cpu-cache`, `cpu-pipeline`, `branch-predictor`, `gpu-core`, `intel8051-simulator` ... | Behavioural simulators | Candidate reference oracles, never bricks |

### 1.2 Every existing block against the seven parts of ING01 section 4.1

Legend: **Y** present; **p** partial (explained); **-** absent. The seven
parts are: **B** builder in inline/module/instance forms; **M** independent
reference model over `BvDomain`; **C** contract (prose, and Warrant); **P** proof
template (`prove(params) -> Receipt`); **S** sabotage set with replay; **K**
brick claim (receipt keyed by name, version, params, netlist hash, citable by
another chip); **G** gates (own README, CHANGELOG, G1-G3, G-sec rows).

`hnl-builder::datapath` (`packages/rust/hnl-builder/src/datapath/`):

| Block | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `half_adder`, `full_adder` | Y | - | p | - | p | - | p | Covered only through the ALU and adders that use them |
| `ripple_adder` | Y | - | p | - | p | - | p | `tests/test_arith.rs` simulates against Rust integers (`hardware-vm`), which is `tested`, not a claim; used inside `ingot4_alu` |
| `incrementer`, `decrementer`, `subtractor` | Y | - | p | - | p | - | p | Inside PC and ALU; no own claim |
| `equal`, `is_zero`, `equals_const` | Y | - | p | - | p | - | p | `is_zero` feeds `jcn_taken`; no own claim |
| `mux_tree`, `decoder_n`, `decoder` | Y | - | p | - | p | - | p | `tests/test_select.rs` simulation only |
| `register` | Y | - | p | - | p | - | p | Inside `acc_cy`, `pc` |
| `up_counter` | Y | - | p | - | p | - | p | Inside `pc` |
| `regfile` (`RegFileCfg`) | Y | Y | p | Y | Y | p | p | Proved by `ingot4-proofs` as `regfile_16x4_r1w2` and the enumerable twin `regfile_4x1_r1w2`; model is `regs_spec.rs`; ids `gate/ingot4/regfile-16x4/*`, so **chip-scoped, not citable** |
| `stack` (`StackCfg`) | Y | Y | p | Y | Y | p | p | Proved at w8, w12, and the twin `stack_d3_w3` with the invariant "stack pointer is never 3"; model `stack_spec.rs`; chip-scoped |

`ingot4-netlist` (`packages/rust/ingot4-netlist/src/`):

| Block | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `alu` (4-bit, `alu_op`) | Y | Y | p | Y | Y | p | Y | Exhaustive (4096 patterns x ops) plus miter; `alu_spec.rs`; `test_sabotage.rs` sweeps **every** cell mutation. Chip-scoped, op codes are Ingot-4's |
| `acc_cy` | Y | Y | p | Y | Y | p | Y | `acc_spec.rs` |
| `decoder` (`decode`, `jcn_taken`) | Y | Y | p | Y | Y | p | Y | Chip-specific table; belongs to the chip, will become `decode-pla` output |
| `pc` (`pc_w8`, `pc_w12`) | Y | Y | p | Y | Y | p | Y | Proved at w8 and w12 (SAT) plus reset; a generic counter-with-load worth promoting |
| `regs`, `stack` | Y | - | - | - | - | - | p | Thin wrappers over the `datapath` generators (`regfile_module`, `return_stack`), proofs go through the generator |
| `top` (`build_top`) | Y | Y | Y | Y | Y | - | Y | Whole-chip: `cpu.txt` refines the `ingot4-isa` machine; not a brick |

Verification crates:

| Crate | B | M | C | P | S | K | G | Notes |
|---|---|---|---|---|---|---|---|---|
| `hw-proof` | n/a | n/a | n/a | engine | `mutate` | receipts | Y | Has the fail-closed receipt discipline; lacks the brick key |
| `hnl-verilog` | Y | - | - | - | - | - | Y | Golden files for two chip tops only; no per-brick Verilog |
| `hnl-verilog-votes` | n/a | gold model from `hnl-aig` | - | - | mutants | `results/*.json` | Y | 22 designs; no brick designs |
| `cpu-lockstep` | n/a | adapters | - | - | `mutation.rs` | - | Y | 4004 only |

**What the audit says.** Of the seven parts, **B** and **G** are in good shape;
**M**, **P** and **S** exist for the five blocks Ingot-4 happened to need and
are written well (independent specs, exhaustive twins, SAT, controls); **C** is
prose only (no Warrant for any block; `ingot4-isa` is the only Warrant-shaped
artefact); and **K** does not exist. The structural gaps are:

1. **No brick key.** Receipt ids are `gate/ingot4/...`. Nothing records "this is
   `regfile` v1 at 16x4 r1w2" in a form another chip can name.
2. **No citation across receipts.** VER18 section 8.8 closes citations within
   *one* run's job list. A second chip cannot cite Ingot-4's `regfile` row.
3. **The cheap bricks are unclaimed.** Adders, incrementers, comparators, muxes,
   decoders, registers and counters are only validated by being inside bigger
   blocks. They are the bricks most often reused.

4. **Inline use cannot be cited.** Ingot-4 calls `ripple_adder` inline
   (`ingot4-netlist/src/alu.rs:176`) and `is_zero` inline (`top.rs:221`), so no
   module exists to hash. Only module/instance-form bricks (`regfile`, `stack`)
   are citable by Ingot-4 (2.1).

There is also a layout fact to design around: `ingot4-netlist` already depends on
`hnl-builder`, so the dependency direction (chip on kit) is right today; what is
missing is a place for **proofs** of kit bricks that is not a chip's program.

---

## 2. What "well validated" means for a brick

A brick is **well validated** when a machine can answer "yes" to every row of
the checklist in 2.11 without a human reading anything. The teaching version: a
brick is like a gauge block in a machine shop. It is trusted because it was
calibrated against a standard (the independent model), the calibration is
written down with the block's serial number (the claim key), anyone can
recalibrate it (`check`), and the certificate becomes void the moment the block
is ground down (a netlist hash change).

### 2.1 What can be cited: the instance form only

A claim is about a **module** and is bound to it by `module-sha`, the
`hnlf-sha256` of the module-as-top (VER18 section 8.2). So **only a brick used in
its module or instance form can be cited.** A brick used *inline* (its cells
emitted straight into the caller's module) has no module of its own, no
`module-sha`, and no claim; it is covered only by the enclosing block's own
claim.

This is not hypothetical. Ingot-4 calls `ripple_adder` inline
(`ingot4-netlist/src/alu.rs:176`) and `is_zero` inline
(`ingot4-netlist/src/top.rs:221`): no `ripple_adder_w4` module exists in its
netlist, and switching those calls to the instance form would change every
downstream hash (which the migration rules of 3.3 forbid). Therefore:

* **Ingot-4's definition of done is to cite `regfile` and `stack` only.** Both
  are already modules (`regfile_16x4_r1w2`, `stack_d3_w8`, `stack_d3_w12`).
  The arithmetic, mux and comparator bricks get their own claims (they are
  validated bricks) but Ingot-4 does not cite them.
* **New chips use the instance form for every brick they want to cite.**
* Slice B1 confirms by hash, before offering a citation, that the module inside
  Ingot-4's top equals the brick's module-as-top; if it does not, no citation is
  offered and the chip keeps its own rows.

### 2.2 The brick claim, its key, and its contents

A **brick claim** is a small, exactly defined set of receipt rows for one
parameter set. Its key is

```
BrickKey = ( name, version, params, module-sha )
```

* `name`: lowercase kebab-case, unique in the kit.
* `version`: an integer `vN` owned by the builder crate. It changes when the
  brick's intended behaviour or interface changes. **Enforced mechanically:**
  a committed table `brick-versions.lock` records `(name, vN, params,
  module-sha)` for every registered parameter set; a test fails if a
  `module-sha` changes while `vN` stays, and a version bump rewrites the table.
  (A pure refactor that leaves the netlist identical changes nothing.)
  **K1a amendment (implemented in `brick-kit::versions`).** The file is a header
  line `brick-versions 1` and then one line per row, strictly ascending by
  `(name, version, params)`: `brick-version <name> v<N> params <p> module-sha
  hnlf-sha256:<hex>`. It is **not** citation-shaped (a row has no module name,
  claim digest or reliance), so it has its own small grammar and does not use
  `CiteLine::parse_with_verb`; the `render_with_verb` comment in K1b that says
  otherwise describes `bricks.lock`, not this file. The comparison fails on: the
  same `(name, vN, params)` with a different `module-sha`; a table version
  higher than the registered one; a current row the table lacks; a table row
  with no current row. The last two are the "a bump rewrites the table" rule,
  and `render_versions` writes it. The digests come from the caller (the proofs
  program), because `brick-kit` builds no netlists. An empty current set and a
  committed table that holds a key twice are refused. **The table cannot enforce
  the bump alone:** a change that edits a builder and regenerates the table in
  the same commit leaves table and build in agreement. `check_transition(base,
  head)` therefore compares the table at the merge base with the head and
  refuses the same `(name, vN, params)` with another digest, a brick whose
  highest version goes down, and a retired `(name, vN)` that returns. K3's CI is
  to feed it the merge-base table; until K3 lands the bump rule is enforced by
  review of the table's diff. Removing a whole brick (or an empty head) passes, and a later change could then
  bring it back at `v1` with another digest; two tables cannot see across changes,
  so stopping a reintroduction from reusing a retired `(name, vN)` needs history or
  an explicit retirement record, a K3 follow-up not handled in K1a.
* `params`: a canonical string (rules in 2.3).
* `module-sha`: as above.

**Claim contents (the manifest row).** Each brick, per parameter set, has one
**manifest row** in its receipt that lists the *required obligation ids* by
brick kind, and a **claim-sha** over exactly those rows:

| Brick kind | Required obligations |
|---|---|
| combinational | a functional row (`.../miter`) and, when the enumerable domain fits the budget, `.../exhaustive` |
| sequential | `.../reset`, the functional step row, and for every declared invariant its `base` and `step` rows; the step row must cite **every** invariant base **and that base's step** and a reset row (VER18 section 8.8) |

**Pairing and the functional row (K1b round 2).** A base and its step pair by
**exact id**: `<S>/base` goes with `<S>/step`, a base with no such step or a step
with no such base is refused, and a step row (`step-equiv`) cites each base **and
that base's step**, not only the bases. A block row named `.../miter` counts as the
functional step row of a `seq` brick, like a `comb` brick's miter, **only as a
`sat-drat` row**. `bounded` goes with the kind `bmc` and its label (`bounded model
check to N clocks ...`, `N >= 1`) and with nothing else: the kind, the label and
the number agree or the row is refused.

**K1b amendment (implemented in `hw_proof::brick` and `ca-assurance-report`).**
v1 has exactly two kinds, `comb` and `seq`. There is no `composed` kind and no
`contains` list in v1: both readers reject extra words and fail closed, and a
later amendment may add `contains` (5.1). The line is

```
brick-claim <name> v<N> params <canonical> module-sha hnlf-sha256:<hex> kind <comb|seq> requires <id,id,...> claim-sha sha256:<hex>
```

The `kind` word is new: without it a sequential brick that omitted its reset row
is indistinguishable from a combinational one. `requires` is **strictly
ascending**, holds 1 to 64 ids, every id inside `gate/brick/<name>/<slug>/`, and
may list **more** than the minimum below. A brick receipt cites nothing in v1.

`claim-sha` is the SHA-256 of the preimage `brick-claim-sha 1\n`, then
`kind <comb|seq>\n`, then **the receipt text lines of exactly the listed rows,
in ascending byte order of the row id, each followed by `\n`**. The kind is in
the preimage (not in the `brick-cite` line, which keeps its thirteen words) so
that a pinned `claim-sha` also commits to the completeness rule the claim was
derived under: re-labelling a `seq` claim `comb` changes the digest. Those lines already carry the specification digest (`spec`)
and the interface digests (`iface`: the structural digests of `Env`, `Inv` and
`Rst`, VER18 section 8.2), so the claim-sha covers *what was checked and under
which assumptions*, not only that something passed. Editing a model, an
environment predicate, an invariant or a reset predicate changes it.

**What is deliberately not in the key.** The engine and tool versions
(`hw-proof`, `cdcl-sat`, `drat-check`) are not in the key, because in this
monorepo `brick-proofs check` regenerates every claim at the repository's HEAD:
a stale engine cannot hide behind an old receipt. **Outside this repository the
key is not sufficient** (a copied receipt would need the engine commit as well);
the kit makes no claim about out-of-repo reuse.

**Required obligations, as implemented** (`hw_proof::brick::required_ids`; the
report re-derives them with separate code). `P` is `gate/brick/<name>/<slug>`.

* `comb`: every row of the key is a **block row** (no reset, invariant, step, bmc
  or refine row); `<P>/miter` exists with method `sat-drat` and is listed;
  `<P>/exhaustive` is listed **when the receipt has it** (the checker cannot know
  whether the domain was enumerable, so presence in the receipt decides).
* `seq`: at least one `reset` row; a functional step row (a `step-equiv` row, or a
  block `.../miter` row); every `reset`, `step-equiv`, `invariant-base` and
  `invariant-step` row and every block `miter`/`exhaustive` row; each invariant
  base has its step and the reverse; every `step-equiv` row cites a reset row and
  **every** invariant base of the key.
* Every listed id is a row of the key, every row of a receipt belongs to some
  claim, the rows of a claim agree on `module-sha` and on the contract digest,
  and one key is claimed by at most one pinned brick receipt.

**What the receipt cannot say.** Completeness is derived from the receipt's own
rows and from the `kind` its claim line states, so a generator that dropped a
reset or an invariant row would look complete. The **kind and the declared
invariant set must come from the registration** (K1a's `brick-versions.lock` and
builder registry), compared with what the claim lists.
**K1a amendment (implemented in `brick-kit::registry`).** A registration declares
`name`, the current `version`, the `kind`, the **declared invariants** and each
parameter set with the module the builder emits. A declared invariant is the part
of a row id between the claim prefix and `/base` or `/step` (`inv` stands for
`<P>/inv/base` and `<P>/inv/step`; one to four segments of `[a-z][a-z0-9_-]*`).
A claim matches its registration when the version and parameter set are
registered, every row of the claim is about the module name the registration
gives that parameter set, the `kind` is equal, and the invariants its `invariant-base` and
`invariant-step` rows name are **exactly** the declared ones: a declared one with
no rows is "missing" (the dropped-invariant case), a row set that is not declared
is "undeclared". A `comb` brick declares none. The registration is also where the
slug collision check, the module-name injectivity (inside a brick and across the
registry) and the grammar of every part are enforced, at registration, failing
closed and leaving the registry unchanged. **Residual.** A registration declares
only the kind and the invariants: a dropped `exhaustive`, `reset` or step row, or
a `seq` brick that declares zero invariants and so cannot be told from one that
lost them, is not caught at registration. The slice that covers it is K3's
`conform` (checklist item 4: the registered `prove(params)` produces the rows of
the required list), and until K3 lands it is caught by review of the receipt.

Receipt ids for brick rows use a distinct family so brick rows are never
confused with a chip's, and the receipt's chip token is `brick`:

```
gate/brick/<name>/<slug>/<obligation>          e.g. gate/brick/regfile/readports1regs16width4writeports2/miter
```

The id family is **settled with a default** (owner questions, section 8): it needed
a short ING00 section 6.1 id-grammar amendment, made in slice K1b. `hw-proof`
already accepted a `gate/brick/` id with chip token `brick` (`check_job_list`
requires `gate/<chip>/`, and `brick` is a valid chip token); K1b added the rule
that every claim of chip `brick` carries a brick tag whose prefix its id extends.
**No `evidence-kinds.json` row was added** (struck from the K1b scope): hardware
row ids are read as plain tokens by `--check-hw-claims` and are never matched
against an evidence-kind pattern, and changing that file would change its digest
and invalidate every committed `assurance_report.json` pin. Add a row when a
manifest that matches by pattern first carries brick ids. On read and at
generation, a brick id has at most 16 `/`-separated segments, none empty, none
`.` or `..`, and a chip receipt may not hold a `gate/brick/` row.

### 2.3 Canonical parameters, slugs, blobs and names

* **Canonical `params`.** `key=value` pairs, keys sorted in ASCII order, joined
  by `;`, no spaces. Integers are decimal without leading zeros; booleans are `0`
  and `1`; enums are lowercase tokens. **Every builder parameter appears, including
  ones at their default**, so adding a defaulted parameter later is a `version`
  bump, not a silent key change. Example: `read_ports=1;regs=16;width=4;write_ports=2`
  (the field names of `RegFileCfg`).
* **Blobs** (a ROM image, a decode table) appear as `name=sha256:<hex>` over a
  canonical byte encoding:
  * *image:* words as little-endian fixed-width integers of `ceil(data_w/8)`
    bytes, in address order, **trailing zero words trimmed** (so two images that
    differ only by trailing zeros, which read identically, share a key);
  * *table:* records `(base, size, select)` as fixed-width little-endian
    integers, **sorted by `base` ascending** (entry order in the source does not
    matter); overlapping or misaligned tables are an error before hashing.
    **K1a amendment (implemented in `brick-kit::blob`).** "Fixed-width" is
    three little-endian `u64` per record (24 bytes). *Misaligned* means a
    `size` that is zero or not a power of two, a `base` that is not a multiple
    of `size`, or a range that passes `u64::MAX`; *overlapping* means two ranges
    that share an address. An image is at most 4 Mi words, a table at most 4096
    records. The digest is SHA-256 over `brick-blob 1\n`, then `image
    <bytes-per-word>\n` or `table\n`, then the encoding: the leading words separate
    the domains, so an image at another word size, a table with the same bytes and
    the empty blob never share a digest (nor equal the SHA-256 of the empty
    string). The digest binds neither depth nor exact data width (trailing zero
    words are dropped, a word is `ceil(data_w/8)` bytes), so every ROM brick's
    params carry depth and data width as their own keys.
* **Bounds and grammars (K1b).** `name`: `[a-z][a-z0-9-]*`, at most 64 bytes, not
  ending in `-`, no `--`, no word a receipt never contains (VER18 8.6). `version`:
  `v<N>`, `N` a plain number from 1 that fits `u32`. `params`: at most 512 bytes,
  at least one pair, keys `[a-z][a-z0-9_]*` sorted ascending and unique, values a
  plain integer, a lowercase token, or `sha256:<64 hex>` (a blob digest). **No
  forbidden word anywhere in `params`** (VER18 8.6): the whole string is split on
  `=`, `;` and `_` as well as the usual `. / -`, so `width=proved` and
  `proved=1` are refused (the params are printed in the report); `improved` and
  `unverified` are other words and pass. The same rule is applied by `hw-proof`'s
  `params_grammar`, the report's `params_ok` and the report's reader of the
  manifest's `brick_cites`.
* **Slug.** `slug` is the concatenation of `<key><value>` for each pair in the
  canonical order, with every non-alphanumeric character dropped and lowercased
  (`read_ports=1;regs=16;width=4;write_ports=2` gives `readports1regs16width4writeports2`),
  when that is at most 40 bytes; otherwise the first 12 hex digits of
  `sha256(params)`. **Collision rule:** within one brick two distinct parameter
  sets must not share a slug; `brick-kit` checks this at registration and fails
  closed (a **registration-time** check in K1a: the receipt readers cannot see the
  other parameter sets). The trailer's full `params` string is the truth; the slug is only an id
  component.
* **Module names are injective in the parameters.** Every builder's module name
  is a pure function of its parameters, and distinct parameters give distinct
  names. Blob-parameterised bricks (`rom-image`, `port-decoder`'s table,
  `decode-pla`) put the blob digest prefix (12 hex digits) **in the module
  name**. This matters because `NetlistBuilder` shares a module by name
  (`has_module`): two builds with different blobs but equal names would silently
  share the first definition, and the second claim would then be about the wrong
  netlist. `brick-kit` ships a test that, over every registered parameter list,
  names are injective, and a test that builds two blob variants in one builder and
  asserts two distinct modules.

### 2.4 The receipt format

Brick receipts are ordinary `hw-proof 1` receipts, **one file per brick** under
the proofs program (`receipts/<name>.txt`, holding every registered parameter
set of that brick), generated by `gen` and re-run byte for byte by `check`.
Everything VER18 puts in a row is unchanged. Additions, all in the optional
trailer region or as new line types so that existing rows stay byte-identical:

| Addition | Meaning |
|---|---|
| trailer on every row of a brick claim: the existing trio plus seven words, `kind <k or block> bounded <n or -> cites <ids or -> brick <name> v<N> params <canonical> contract <sha256:hex or ->`, all or none | The key minus the hash, and the contract digest (`-` until K6). A slice-1 brick row (no kind) prints `kind block bounded - cites -`; `block` is refused on a row without the brick words. Parsed in two places (`hw-proof` and `ca-assurance-report/src/hardware_receipts.rs`); both changed in K1b |
| `brick-claim` line (2.2) | The manifest row: kind, required ids and `claim-sha` |
| `brick-cite` line (in a *chip's* receipt), exactly `brick-cite <name> v<N> params <p> module <M> module-sha <h> claim-sha sha256:<hex> relies <ids>` | "This chip's module `<M>` has `module-sha` equal to brick claim `<key>`; it relies on obligations `<ids>`". **It has no method, no verdict and no CNF**, which today's row parsers require; it has its own line grammar rather than a row with dashes |

Line order in a receipt: `claim` rows, then `brick-claim` lines **strictly
ascending by key**, then `brick-cite` lines **strictly ascending by key** (no key
twice), then `end`. Both readers also apply one value grammar to every one of the
25 head fields and to the `chip`, `budget` and `enum-bits` lines.

The report required the manifest's chip to equal the receipt's chip; K1b amends
that to admit a receipt of chip token `brick` **only if a `brick-cite` in the
chip's own receipts reaches it**, and then only the rows the citations rely on
enter the manifest (each equal to its receipt line). A pinned brick receipt that
no citation reaches is refused, as is a manifest whose own chip is `brick`, and
one key claimed in two pinned brick receipts. The manifest lists its citations
in an optional `brick_cites` array (`brick`, `version`, `params`, `claim_sha`,
`relies`, `label`, `requires`) that must equal the receipts' `brick-cite` lines in
order. **K1b round 2 decisions.** `version` is the **string** `"v<N>"` as in a
receipt (a JSON number would also read as `1.0` or `1e0`, spellings no receipt
has: the report's JSON reader keeps numbers as floating point, so the string is
the only exact form); `requires` is the count of rows the claim lists (1 to 64),
so the report can print how much of the claim a citation relies on; each `relies`
element is **exactly one id** (no commas) and the array is at most 64 long,
checked before any join. The `label` is `pinned` or `re-run` and is **the chip
client's own statement**, which the report cannot verify: it prints
`label <x> (claimed)`, and the README says the same. The report line is

```
brick-cite <name> v<N> params <p> | label <x> (claimed) | <rung> | relies <n>/<m>
```

with `<n>` relied rows of `<m>` the claim lists. (The rung of the claim's own
non-relied rows is not computable from the manifest, which carries only the relied
rows, so it is not printed; `relies n/m` says how much of the claim is relied on.)
Nothing in a receipt says `proved`; labels stay `checked`,
`exhaustive`, `bounded(N)` (VER18 section 8.6).

### 2.5 How a chip cites a brick, and how `check` re-verifies it

The chip commits a **lock file**, `bricks.lock`, one line per brick instance it
cites. The lock pins the **claim-sha**, not the family receipt file (so an
unrelated edit to the same brick's other parameter sets does not invalidate the
chip, which also gives one receipt per brick rather than one per family):

```
brick regfile v1 params read_ports=1;regs=16;width=4;write_ports=2 module regfile_16x4_r1w2 module-sha hnlf-sha256:2048... claim-sha sha256:9c1e... relies gate/brick/regfile/readports1regs16width4writeports2/miter,gate/brick/regfile/readports1regs16width4writeports2/reset
brick stack v1 params depth=3;width=12 module stack_d3_w12 module-sha hnlf-sha256:1... claim-sha sha256:7a02... relies ...
```

Ingot-4's lock has exactly these two kinds of line (2.1). A new chip's lock may
list any brick it instantiates in module form.

**K1a amendment: the lock file grammar (implemented in `brick-kit::lock`).** A
lock line is a `brick-cite` line with the verb `brick` (thirteen words, read and
written by `CiteLine::parse_with_verb` and `render_with_verb`), so a lock line
and the `brick-cite` row it becomes differ in one word. The file is untrusted
text: UTF-8, 1 byte to 1 MiB, 1 to 256 lines, every line ends in `\n`, no
`\r`, blank line, comment, tab or double space; lines are strictly ascending
by `(name, version, params)` (so a key twice is refused); a module name is cited
on one line only; and the module is a netlist identifier
(`[A-Za-z_][A-Za-z0-9_]*`), which is narrower than the receipt grammar
(`/`, `.` and `-` are refused). Before step 1 the chip's `check` also resolves
each line in the **registration** (step 0): the brick at that version and that
parameter set must be registered, and the line's `module` must be **the module
name the registration gives that parameter set**. The module digest is the
caller's: the module `M` must be reachable from the chip's top (a module that is
defined and never instantiated is not in the chip), which `brick-kit` cannot see
and K3's `brick-proofs` enforces when it builds the closure. `check_lock` returns
the step-3 `brick-cite` line with each passing line, and offers no way to render
one for an unchecked lock. A lock with no line is refused rather than
read as "cites nothing"; a chip with no citations has no `bricks.lock`.

`check` for the chip, in order, failing closed at each step:

1. **Rebuild** the chip netlist; for each lock line find the module by name,
   convert it module-as-top, compare `hnlf-sha256` with the lock's `module-sha`
   (VER18 section 10.2 conditions 7 and 10, reused).
2. **Find the claim.** Open the brick's receipt (regular file, size-capped, as
   `cli.rs` does), find the `brick-claim` line for the key, recompute the
   `claim-sha` from the listed rows and require it to equal the lock's; require
   that **every obligation the brick kind requires (2.2) is listed** and that the
   `relies` set the chip declares is a subset of the rows, **closed under row
   cites** (relying on a row means relying on the rows it cites) **and includes
   the kind's minimum** (K1b round 2): for `comb` the `<P>/miter` row; for `seq` a
   reset row, a functional step row, and every invariant base and step. Without the
   minimum a citation could rely on one weak row and rank above the brick. A claim
   that lacks a required obligation is refused, even if its other rows are perfect.
3. **Emit `brick-cite` rows** (ids stay chip-scoped, so the chip's existing
   evidence ids persist; see 3.3) recording the obligations relied on.
4. **Report the weakest link.** A citing row ranks no higher than its weakest
   cited row (VER18 section 8.8); a citation's rung is the minimum over the
   **relied rows only**, not over every row of the claim.

**What K1b does not check.** The two readers (`hw-proof` and the report) verify
the receipts: that the claim lists what its kind needs, that `claim-sha` and the
cite agree, and that the module digest the cite names is the claim's. They do
**not** check that the chip netlist contains a module `M` whose module-as-top
digest is that `module-sha`: that is step 1, and it belongs to the chip's own
`check` (K1a and K3), which rebuilds the netlist.

Two depths with two **distinct labels in the report** (a VER18 section 8.8
amendment made in K1b):

* `check` (default): steps 1 to 4. The citation is labelled **pinned**: the brick
  receipt is trusted to be current because its own CI job ran `brick-proofs
  check`, which is why the lock pins the claim-sha.
* `check --deep` (release gate F10 and any lock change): additionally re-runs the
  cited brick claims in memory (miters, DRAT, enumerations, controls). The
  citation is labelled **re-run**.

**Change detection.** A chip's proofs program depends on `brick-proofs` (as a
library) and on `brick-models` in its `Cargo.toml` and BUILD, so the build tool's
dependency graph re-runs the chip's check when a brick or its model changes. A
chip that only pinned a lock file, with no crate edge, would never be re-run.

### 2.6 What invalidates a claim

| Change | Effect | Why |
|---|---|---|
| Any change to the module-as-top bytes (cell added, net renamed, order changed) | **Claim void.** `module-sha` mismatch (step 1); `brick-versions.lock` test fails unless `vN` bumps | The claim is about bytes; renames count |
| Any parameter change | **Different key; no claim** | A claim at width W is not a claim at 2W |
| `vN` bump | Chips re-pin | A behaviour change is a different brick |
| A model file, `Env`, `Inv` or `Rst` change | `claim-sha` changes (spec and `iface` digests are inside it) | The model and the assumptions *are* the evidence |
| Contract text change | `contract` digest changes | Contract and netlist travel together (G7) |
| Engine change that alters any row | `brick-proofs check` fails until regenerated | Receipts are reproducible |
| Sabotage set change | The control index in the row changes | A weaker set must be a visible diff |

### 2.7 The independent reference model

Every brick ships a model written **separately** from the builder, never
wrapping it (ING00 G4). Three layers, strongest last:

1. a **native model** (`NativeIo -> NativeOut`, plain integers) for the
   exhaustive row (`with_native`);
2. a **`BvDomain` model** (`Spec::eval`), "written in the other style" (VER18
   section 7.5) so a copied bug is not shared between the two forms;
3. an **independent oracle**: a historical simulator where one exists
   (`intel4004-simulator` for ROM/RAM/port behaviour, `intel8008-simulator` for
   Ingot-8's port instructions), otherwise a separately written behavioural Rust
   model. **Where no historical simulator exists** (UART, timer, `vga-timing`,
   `ram-flops`), the brick needs a **third oracle** (a second behavioural model by
   a different method, for example a closed-form waveform generator beside a
   state-machine model) **or** the model must come from a **different author
   session than the builder**, recorded as two distinct session ids in the
   contract's provenance lines and checked for inequality by `conform`.

Independence is enforced mechanically:

* `brick-models` must not depend on any `hnl-bricks-*` crate or `hnl-builder`,
  and the builder crates must not depend on `brick-models` (a test parses the
  Cargo manifests and fails on an edge either way); a source scan checks that no
  model file calls a builder function.
* **The `spec` digest hashes every model file the brick uses**, not a single
  caller-supplied string (today `hw-proof` takes one string at `prove.rs:481`).
  The brick registration lists its model files; `brick-proofs` hashes their
  bytes into `spec` with `Claim::with_model_files`
  (`hw_proof::brick::spec_source_of_files`): `0xFF`, `spec-files 1`, then per file
  `file <name> <len>`, the bytes and a newline, **sorted by name** (plain
  concatenation would let bytes move between files). Names are paths relative to
  the brick's source directory and canonical (no leading `/`, no `//`, no `./`,
  `.` or `..` segment, no trailing `/`); at most 64 files and 4 MiB. The leading
  `0xFF` byte cannot start a `&str`, so the encoding is domain-separated from the
  single-string API, whose digests are unchanged: **a one-file list does not hash
  like the same text as a string**, and a test checks the list equals
  the set of files the model module actually imports.
* **Model sabotage** is kept: a deliberately wrong model (one operator swapped)
  must be rejected against the unmutated netlist, which shows the model is not
  vacuous.

### 2.8 The sabotage set and mutation coverage

Evidence that only passes is worthless. Four kinds, all required, using the
names of `hw-proof/src/mutate.rs`'s catalogue (`Sibling`, `MuxSwap`,
`FlopSibling`, `ResetNetwork`, `Invert`, `Stuck`, `SpecFlip`; `Identity` is the
no-op control):

1. **Engine control (mandatory).** Every claim carries a control from the
   catalogue that must come back SAT and replay (VER18 section 7.2).
2. **Sweep.** For a brick with an exhaustive row, **every** single-cell mutation
   of the module is run through the check with **zero unexplained survivors**
   (the pattern of `ingot4-netlist/tests/test_sabotage.rs`). A mutant that no
   claim kills is allowed only if it is **checked equivalent**: a miter between
   mutant and original is UNSAT with DRAT. Two scopes, and only one is a
   non-event. Equivalent **everywhere** (no constraint used: a redundant gate)
   leaves the score's denominator. Equivalent **only under the claim's own `Env`
   and `Inv`** (the claims are narrower than the design at that cell; equality
   there is one-step equality on the constrained points) stays in the
   denominator, so the score is below 100%, and it fails
   `sweep-constrained-equivalent` unless the brick states, for that parameter
   set, an expected count and a reason. Mutation score = killed / (total -
   checked equivalent everywhere); it is 100% for a brick with no constrained
   equivalent. (Implemented in K4 as `hw_proof::sweep` and conform row 5c; the
   decisions where it narrows or adds to this text are listed in 2.14.)
3. **Full SAT sweep on the real instance.** The real instance is swept in full by
   SAT, not a sample: VER18 section 12.4.2 is the precedent (2,750 edits on the
   whole-CPU netlist). The twin (small parameters, same generator) carries the
   enumerated sweep and is a separate claim id (`.../twin/...`); it supplements,
   never replaces, the real-instance sweep. A real instance too large to sweep in
   budget is **not validated** at that size and the brick says so.
4. **Named sabotage** (per brick, written by hand): plausible *design* bugs (a
   carry dropped at bit k, a write enable ignored, an off-by-one terminal count,
   two selects active, a divisor one too long), listed in the contract and in
   section 4, each rejected with a replayable counterexample. Plus **model
   sabotage** (2.7).

### 2.9 Exhaustive limits versus SAT

The numbers, stated exactly (they are limits of the engine, not of this document):

* `ingot4-proofs` runs with `enum-bits 24` (the setting in its receipts).
* The engine ceiling is `MAX_ENUM_BITS = 30` (`hw-proof/src/limits.rs`).
* **The binding limit is `MAX_ENUM_WORK = 2^30`**: enumeration work is 64-lane
  words times AIG nodes. At 24 input bits that is `2^18` words, so the budget
  allows only **about 4,000 AIG nodes**; a bigger module at 24 bits is refused
  even though 24 <= 30.
* `MAX_STATE_BITS = 1024`: a sequential module with more state bits cannot be
  checked at all (this caps flop RAM, section 4.1).
* `MAX_BMC_DEPTH = 32`, and `bmc` is a **state predicate** ("no reachable state
  within N clocks violates P"), not a waveform check (used for time-dependent
  bricks in 2.10).

| Module size | Method | Rung |
|---|---|---|
| input + state bits at most 24 **and** within `MAX_ENUM_WORK` | exhaustive enumeration, `domain: full`, plus the SAT miter, which must agree | `exhaustive` plus `checked` |
| larger, combinational, up to 64 bits wide | SAT miter against the `BvDomain` model, DRAT checked | `checked` |
| larger, sequential, up to 1,024 state bits | `step` claim under a reset claim, with invariants where needed | `checked` |
| sliced bricks (wide adders, ALUs) | slice composition (ING01 4.3): exhaust the slice, SAT the composition | `checked`, both receipts recorded |
| multipliers and dividers beyond 8x8 | exhaust to 8x8, then structure plus SAT per row, else `bounded(N)` and say so | `exhaustive` / `bounded(N)` |
| memories | one cell or line exhaustively; the array by SAT at a small instance plus an invariant; parametric symmetry stays a stated assumption | `checked` at the instances checked |

Every brick ships **two instances**: the **real** one and an **enumerable
twin** (same generator, tiny parameters), which is evidence that the generator and
not one lucky instance is right.

**Sizing a twin.** "Enumerable" for the `exhaustive` row (24 bits) is not enough:
conform row 5c (2.14) also wants every mutant of the twin enumerated within the
sweep's work cap of 2^20. That work counts netlist against concrete
specification, `ceil(2^n / 64)` words times about (AND nodes + port bits + 1), so
a sequential brick's twin fits at roughly **17 to 19 free bits** (state plus
inputs, clock left out). `gpio` is the example: width 3 (23 bits) has an
`exhaustive` row but is past the sweep cap, so it is registered as a real
instance and width 2 (17 bits) is the twin.

### 2.10 Time-dependent bricks: the GPU00 section 7.5 pattern

UART, `vga-timing`, timers and watchdogs are about *sequences of clocks*, which
`bmc(N)` (depth at most 32, a predicate over states) cannot express. The kit does
**not** label such bricks `bounded(N)` for a waveform. The pattern, shared with
GPU00 section 7.5, has three parts and the report shows the **weakest**:

1. **Netlist equals a small spec machine, from every state.** A `step`
   (or enumeration, when it fits) claim that the netlist's next-state and outputs
   equal a small, separately written *spec machine*'s, for every state and input.
   Rung `exhaustive` for a twin, `checked` for the real instance.
2. **The spec machine alone produces the right sequence.** A check of the spec
   machine by itself (not the netlist) that it emits the frame (UART start, data,
   stop; VGA sync run lengths and line/frame totals). Rung `exhaustive` over all
   bytes and divisors in range when small enough, else `tested`.
3. **A from-reset simulation at the pins.** The netlist is simulated from reset
   for the whole frame and the pin waveform is compared with an oracle. This is
   `tested` and is recorded in the brick's `conform` report and README, **not in
   the receipt** (v1 defines no "simulated N clocks from reset" row kind; if one
   is wanted later it needs its own definition and rung, and until then nothing
   calls it `bounded(N)`).

Per-clock invariants (bit counter in range, `x < h_total`) are ordinary
`invariant` claims inside part 1.

### 2.11 The contract and Warrant `Bits<N>`

Each brick has `contracts/<name>.md` and, when VER04w slice 4 (the evaluator,
PR #21537 at the time of writing) has landed, `contracts/<name>.warrant` under
`profile hardware`. The contract states **assumes**, **guarantees**,
**defined but unused** combinations, **timing in clocks**, **reset state**,
**provenance** (builder and model author sessions), and the **named sabotage
list**. A combinational guarantee is a pure `model`:

```
profile hardware
model Nibble = Bits<4>
model add_c(a: Nibble, b: Nibble, cin: Bool) -> Bits<5> =
    zext<5>(a) + zext<5>(b) + (if cin then bits<5>(1) else bits<5>(0))
```

The three-way agreement (Warrant evaluator, native model, `BvDomain` model) is
mechanical. Until slice 4 merges the receipt's `contract` field is `-` and the
brick README says `contract: pending` (ING00 9.4). Limits stated honestly:
`Bits<N>` is at most 16 bits wide, so a wide brick's Warrant contract is stated at
its slice width; sequential contracts need `machine`/`refines`, which is not
built, so they are combinational next-state functions until then.

### 2.12 Verilog emission and the external votes

Every brick instance is emitted through `hnl-verilog` and added to the
`hnl-verilog-votes` corpus (`src/corpus.rs`): Yosys (equivalence against the gold
model from the `hnl-aig` cut), Icarus (event simulation against `hnl_flat::
Machine`), Verilator (lint and time zero); CI `check` regenerates and compares
`results/<name>.json` without the tools. These are **votes**, not proofs: the
brick README says "voted: yes (tool versions)", required for `validated`, with no
effect on the rung. A `rom-image` becomes a case table and the vote compares it
with the image.

### 2.13 The G-sec rows

Kit crates are pure (ING00 9.3b): `#![forbid(unsafe_code)]`, empty
`required_capabilities.json`, capability analyzer in `BUILD`, `assurance-profile.
json`, `ca-assurance-report --check`. Bricks take *parameters*, not untrusted
bytes, so the hostile-input rows apply **at the parameter boundary**:

| Row | What the brick crate must show |
|---|---|
| CWE-20 / 190 / 704 | Every parameter has a documented range; out of range (zero width, depth not a power of two where required, overlapping decode ranges) returns a typed `BuildError`, never a panic; boundary rows at `min-1`, `min`, `max`, `max+1`, `usize::MAX` |
| CWE-400 / 770 | A hard cap on cells per brick with an attack test (as `hnl-builder/tests/hostile_resource.rs`) |
| CWE-407 | Builders linear or quadratic at worst; a worst-case work-budget test |
| CWE-674 | Builders iterate; instance depth stated and tested |
| panic-freedom | A fuzz corpus of parameter tuples asserts `Err`, never panic |
| CWE-502 | The lock file, `brick-claim` lines and receipts are untrusted text: covered by `brick-kit` and K1b with a rejection corpus at every position |
| memory-safety and capability classes | Machine-excluded by the analyzer |

### 2.14 The checklist (`brick-proofs conform`)

A brick is tagged **validated** only if `conform` finds, per catalogue entry and
registered parameter set:

1. builder in module and instance forms (inline optional, never cited), range
   doc, typed errors, injective module names (2.3);
2. a model in `brick-models`, the independence tests, the spec digest over every
   model file (2.7);
3. `contracts/<name>.md` (and `.warrant`, else `contract: pending`) with
   provenance;
4. a registered `prove(params)` producing the rows of 2.2's required list and the
   `brick-claim` line;
5. an engine control per claim; the full real-instance sweep and the twin sweep
   with no unexplained survivor; named and model sabotage rejected;
6. a real instance and an enumerable twin; for a time-dependent brick, the three
   parts of 2.10;
7. a current committed receipt (`brick-proofs check` green) and the
   `brick-versions.lock` row;
8. the Verilog votes result committed and current;
9. README quality-gates section (G1-G7, G-sec each met or pending), CHANGELOG
   shard, G1 95%, G2 hostile-parameter tests, G3 integration, assurance report
   with no open row.

A second command, **`brick-proofs conform --chip <lock>`**, runs from the *chip
side*: for each lock line it checks the brick is `validated`, the lock's
claim-sha is current, and the chip cites the module in instance form. (Listing
the consumers of a brick from the brick side would need every chip crate as a
dependency, which the kit must not have.)

**K3 amendment (implemented in `code/programs/rust/brick-proofs` and
`code/packages/rust/brick-models`).** What `conform` does with each checklist
row, and the **named reason** each failure carries (a failure is a `Reason`
variant, printed as `conform: <brick>: <reason-name>: <detail>`; a test asserts
the name, never only "fails"):

**Threat model.** `conform` guards against honest mistakes, drift, and the obvious
ways to route around the rules. It is **not** a defence against an author who sets
out to deceive it: such an author can edit `conform` itself, so code review is the
backstop. Three consequences are built in. `conform` **refuses what it cannot see
through** (macros, `#[path]`, `include*!`, TOML string escapes and multi-line
strings, a path dependency without a manifest) instead of interpreting it. Every
**binding it reports is a byte or digest equality `conform` computes itself** (the
model files against the disk, the module digest from `build`, the receipt against
the regenerated one), never text the brick supplies. And the rows below say exactly
what is checked, and no more; where a check is a name-based scan rather than a proof
of absence, the row says so.

**Known limits (recorded, not handled in K3; follow-ups).** (1) A `.cargo/config.toml` or
`rust-toolchain.toml` at or above the crate root can change what cargo compiles (`build.rustc`,
`paths`, `[patch]`-like overrides); an allow-list of those files is a follow-up. (2) A timed-out or
over-cap `git` run is killed, but not its process group, so a grandchild process of `git` could
outlive it. (3) `hw-proof` itself and `crate::kit` are trusted code under review.

| Row | Check | Reason names |
|---|---|---|
| 1 | the registration is accepted by `brick_kit::Registry` **built from every registered brick together** (grammars, slug collision, module-name injectivity, so a collision between two bricks fails both); every registered parameter set builds its module-as-top, and that module has the registered name; every hostile parameter tuple the brick lists gives a typed `Err` | `registration`, `module-name`, `params-accepted` |
| 2 | (a) no model file names a builder (a source scan outside comments and string literals, including byte, C and raw strings, for `hnl_builder`, `hnl_bricks_*`, `NetlistBuilder`); (b) no model file pulls in code the scan cannot see: `#[path]`, `include!`, `include_str!`/`include_bytes!` of anything but the file's own name, `extern crate`, `mod x;`, any `crate` path that is not `crate::models::<m>`, any glob, nested or aliased `crate`/`super` import; (c) **each listed model file is, byte for byte, the file `brick-models/src/models/<name>` on disk** (the brick's own text is not evidence of what the model is); (d) the brick's builder file `src/bricks/<name>.rs` defines no model and **names its model only from `brick-models`**; it is a **token allow-list scan**, not an interpretation. (1) The identifiers `Spec`, `Pred`, `SpecIo`, `SpecOut`, `NativeIo`, `NativeOut`, `BvDomain` are refused (so no `impl hw_proof::Spec`, however qualified, and no model closure), as are `macro_rules`, `macro`, `$`, `mod`, `extern`, `move`, `include!`-family macros and `#[path]`. (2) **Every `use` starts at an allowed root** (`crate::kit`, `brick_kit`, `brick_models::models::<own model>`, `hnl_*`, `hw_proof`, `std`, `core`, `alloc`) and has no glob; `super::`, `self::`, a leading `::` and any other `crate::` module are refused, and **a path written inline** (`other::Model::new()`) must start at a name the file imported, an allowed root, a prelude name or a type the file defines itself. A model needs `impl Spec` or `impl Pred`, so the allow-list is only as good as the claim that no allowed root other than `brick-models` implements them; **that claim is checked, not assumed**: (i) no `hnl-*` crate under the packages root reaches `hw-proof` through its path dependencies (so none can implement `Spec`), (ii) no source file of `brick-kit` (which does depend on `hw-proof`) has `impl <path>Spec for` or `impl <path>Pred for`, or renames the trait with `as`, and (iii) none of the fixed modules of `brick-proofs` (`PROOFS_MODULES` and `bricks/mod.rs`) does either; the scans are token-level, so comments and string literals do not count, and a trait bound (`impl<S: Spec> T for X`) is not an implementation (`model-in-brick`). `hw-proof` itself, which defines the traits, and `std` are not scanned. A model in a sibling module (`brick-proofs/src/shared.rs`, `use crate::shared::{...}`) is `model-in-brick`. A brick file may also not name `with_env_parts` or `from_parts` (closures that write an environment or a model)  (3) The file must name `brick_models::models::<own>`; a name imported from it is not re-bound (`let`, `fn`, `static`, `const`, `as`, a pattern or closure parameter), a lower-case one is only called, and every `.with_native(` takes a call of such a name (a closure, a `let`-bound value or a local function there is `model-in-brick`). (4) `brick-proofs/src/` holds only the known modules (`lib.rs`, `main.rs`, `cli.rs`, `conform.rs`, `chip.rs`, `independence.rs`, `index.rs`, `io.rs`, `kit.rs`, `git.rs`) and `bricks/` of regular `.rs` files, none a link, so a sibling model file cannot be added silently (`model-crate-layout`). Consequences: a brick file cannot hold `#[cfg(test)] mod tests` (brick tests live in `tests/`), and a sequential brick takes its `Pred`/`Spec` values as concrete types from `brick-models`. The check is name-based: a model smuggled under other names, or placed in `crate::kit` (reviewed code, in the allow-list), is out of its reach and is for code review; (e) the manifest scan (a manifest with a backslash, `"""` or `'''` is refused, since an escape can spell a name; a path dependency with no `Cargo.toml`, an absolute path, a path outside the packages root, and a crate other than the packages root that declares a `[workspace]` are errors; `workspace = true` resolves against the packages root; the walk visits at most 512 crates; the dev-dependencies of a crate other than `brick-models` are not followed; **git and registry dependencies of an intermediate crate are not walked** (there is nothing on disk to read), and `brick-models` itself may declare none: a dependency that is not a path or `workspace = true` is `model-crate-layout`): no edge from `brick-models` to `hnl-builder` or any `hnl-bricks-*` crate and none the other way, where a dependency is known by its key, its `package = "..."` and the directory of its `path`, in `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, `[target.<cfg>.*]`, the dotted and top-level forms, and **path dependencies are followed transitively** (the builder crates are `hnl-builder` plus every `hnl-bricks-*` directory under the packages root); (f) the model-file list equals the set of files the model imports; (g) the receipt's `spec` digest equals the digest over exactly that file list; (h) **the model crate is the crate whose files were hashed**: `brick-models/src/lib.rs` is exactly `#![forbid(unsafe_code)] pub mod capabilities; pub mod models;` (compared as code, comments aside), so no `#[path]`, inline module or re-export can swap the module; every header and key of `brick-models/Cargo.toml` is read with the manifest reader (spaces and quotes normalised: `[ lib ]`, `["lib"]`, `[[ bin ]]`, `lib . path`, `"build" = ...`, a top-level `lib = { ... }` are what they look like) and its **first segment must be `package`, `dependencies`, `dev-dependencies` or `lints`**, so any `lib`, `bin`, `example`, `test`, `bench`, `target`, `build`, `features`, `workspace` or `patch` is refused; **an inline table outside `[dependencies]` and `[dev-dependencies]` is refused** (`package = { build = ... }` would hide a refused key); `package.build`, `package.autobins`, `package.autoexamples`, `package.autotests`, `package.autobenches`, `package.autolib`, `package.workspace` and `package.links` are refused; there is no `build.rs` at the crate root; `src` and `src/models` are real directories (not links) and `src` holds only `lib.rs`, `capabilities.rs` and `models/`; `capabilities.rs` passes the hidden-import scan; every entry of `models/` is a regular file and the generated `models/mod.rs` is index-checked | `model-imports-builder`, `model-imports-hidden`, `model-files-mismatch`, `model-in-brick`, `manifest-edge`, `model-files`, `spec-digest`, `model-crate-layout`, `index-stale` |
| 3 | `contracts/<name>.md` exists and has the sections *Assumes*, *Guarantees*, *Defined but unused*, *Timing*, *Reset state*, *Provenance*, *Named sabotage*, **each with text under its heading** (a heading is empty when every line under it is blank, `-`, `TBD` or `TODO`, in any case; one other line is enough); with no `.warrant` file it must say `contract: pending` | `contract-missing`, `contract-incomplete`, `contract-not-pending` |
| 4 | `prove` runs for every registered parameter set and the receipt holds the brick-claim lines; **the claims and every receipt row are about the module `build(params)` returns**, **and the receipt is the engine's own text**: `kit::receipt` records what the engine returned and refuses a `prove` whose answer is not that text, byte for byte, from exactly one engine call (a brick cannot write or edit its receipt); `conform` computes `module_digest(build(params))` itself and compares it to the module digest of each claim and row; every obligation the brick **declares** for a parameter set (`miter`, `exhaustive`, ...) is a row the claim lists, the declaration is **at least a minimum derived from the kind and the role** (a combinational brick: `miter`, and `exhaustive` for a twin or whenever the inputs fit the 24-bit enumeration bound; an empty or smaller declaration is `obligation-missing`), and the claim matches its registration (`Registry::compare_receipt`) | `prove-failed`, `obligation-missing`, `registry-mismatch`, `netlist-not-built` |
| 5 | the brick lists at least one **model sabotage** (a deliberately wrong model) and each is **rejected, for every registered parameter set, with the engine's counterexample** against the unmutated netlist: the engine runs once per claim on a netlist whose digest `conform` has compared to `build(params)` and a claim id that names a registered parameter set (otherwise `netlist-not-built`); `Ok` is `sabotage-accepted`, and any error that is not a counterexample (the brick's `prove` answering "not implemented", an unknown sabotage name, a budget or build error) is `sabotage-not-run`; every row of every claim carries its engine control (`sat`, `killed`) with a control index (**5c: every single-cell mutant of every registered instance is killed or equivalent, none only under the claims' `Env` and `Inv` unless the brick says why, and every twin enumerated in full, as is the one real set of a brick that declares no size parameter (row 6, B1a: with no twin, its own sweep carries the enumeration); see the K4 paragraph below**; **row 5a is vacuous through `conform` today**: the engine writes the control itself, so a regenerated receipt always has it; the check guards a future engine or a hand-edited receipt, and is tested on altered text directly) | `control-missing`, `sabotage-accepted`, `sabotage-not-run`, `netlist-not-built`; **5c** `sweep-survivor`, `sweep-not-run`, `sweep-constrained-equivalent`, `sweep-not-enumerated` |
| 6 | at least one parameter set has the role `real` and at least one the role `twin`, **except that a brick whose required `no_size_parameter()` hook answers `true` (B1a: a block with nothing to scale, the full adder) registers exactly one set, role `real`, and that set must itself have a row that says `method enumerated` and `domain full`; it is accepted instead of a twin (a renamed copy of the same gates would be a second claim about one circuit, not generator evidence), and its row-6 report line says so (`6 no size parameter declared: one real set, enumerated`)**; otherwise the twin has a row, among those its claim requires, whose own fields say `method enumerated` and `domain full` (not an id ending in `/exhaustive`) | `no-real-instance`, `no-twin`, `twin-not-enumerated`, `exhaustive-not-full`, and for a size-less brick `parameterless-shape` (more than one set; none is `no-real-instance`) |
| 6c | a `/miter` row says `collapsed no` unless the brick declares that parameter set's collapse with a reason (`collapsed_miter_reason`, required, no default); a declaration whose miter does not collapse is stale. A declaring set must be wiring and registers only, and this is **checked**: `build(params)` has no combinational cell (flops are allowed). A declaring brick needs, for **every** registered set (real ones too), a required row `method enumerated`, `domain full`, checked against the native function, and a sweep enumerated in full with no survivor and no equivalent mutant. **That sweep says nothing about wiring**: with no cell it is flop and reset edits only. So every declaring set must also reject, with a counterexample, every **wiring sabotage** that `conform` makes itself (row 5d's wiring cases): each flop `D` and output bit rewired to every other constant, input bit or flop `Q`, each flop reset and set pin rewired to every other constant or input bit (never a `Q`: HNLF refuses it, `ResetNotStateIndependent`, so it would give no verdict), never a clock, and every pairwise swap that keeps a `Q` off reset and set pins. The counterexample must come from a functional (step or comb) claim; a `reset` claim's rejection does not count. The `## Evidence` section of a declaring brick's contract says `` `trivial-miter` `` (backticked), and no other brick's mentions it. Only `/miter` rows are read for the collapse: a `reset` row may be `propagation-only` | `miter-collapsed` |
| 6b | **the time-dependent pattern of 2.10, never opt-in.** A brick declares `time_dependent()` in its registration; a declared brick whose `pattern()` returns no parts fails, and so does one that returns parts without the declaration. Part 1 is read from the receipt's own rows (`checked` for a real set that has a `sat-drat` row, `exhaustive` for a twin that has an `enumerated`, `domain full` row; a row counts as `sat-drat` evidence only if it says `collapsed no`, whatever its id); the text says "from every state" only when every real set has a block `sat-drat` row with `inv -` and `env -` and every twin a `domain full` row, and says "under the invariant" otherwise. Parts 2 and 3 are run by the brick and are not receipt rows: only part numbers 2 and 3 are accepted, each once, **part 2 may claim at most `exhaustive` and part 3 at most `tested`** (a rung above that is a failure, whatever the brick says), and the report prints each part's rung and domain and the weakest of all. The words are `tested` < `exhaustive` < `checked`; there is no `bounded` | `pattern-failed` |
| 7 | the committed receipt `receipts/<name>.txt` equals the regenerated one byte for byte; the committed `brick-versions.lock` holds a row for every registered parameter set with the current `module-sha` (`brick_kit::check_versions`) and the table holds **no row for a brick that is not registered** (`lock-stale`); if a merge-base table is given, `check_transition` passes | `receipt-missing`, `receipt-stale`, `lock-not-pinned`, `lock-transition`, `lock-stale` |
| 8, 9 | the Verilog votes (K5) and the README quality-gates section, the changelog shard and the G1 coverage figure (repository gates) | reported as `pending`, never as a pass; they cannot fail K3 |

Added by B14 (#21575): row 6b above, and the rule that the `spec` digest of a `kind reset` receipt row is the digest of the model files followed by `0xff` and one zero byte per flop of the netlist `build` returns for that row's parameter set (so editing the stated initial state regenerates the row); a `reset` row whose id matches no registered parameter set is a `spec-digest` failure, not a comparison against the bare digest. `conform --chip` judges each cited brick among all registered bricks.

Differences from the text above, decided in K3: **the sweep and the named design
sabotage of row 5 were left to slice K4** (K3's `conform` said `pending (K4)` for
them), so row 5 in K3 was the engine control plus the model sabotage. **K4 implemented
the sweep as row 5c (below); the named design sabotage is still `pending`, now as row
5d**: it needs a hand-written netlist mutator per brick, which K4's slice row (7) does
not list. (One part is implemented: the wiring sabotages of a declared collapsed miter,
made by `conform` and required by row 6c.) **The twin is a parameter
set with a declared role**, not a separate claim id: a registration says which of
its parameter sets is `real` and which `twin`; the claim ids stay
`gate/brick/<name>/<slug>/...`. The registered **`prove` is one function per
brick** that proves every registered parameter set and hands the jobs to the
engine (`gen_brick`), because the receipt is one file per brick and holds all of
its parameter sets. The **declared obligations** are a list per parameter set in
the brick file (the residual that 2.2 leaves to `conform`). Wherever the minimum demands `exhaustive`, a row that says `method enumerated` and `domain full` must exist, for a real instance whose inputs fit the bound as for a twin (`exhaustive-not-full`; row 6 keeps `twin-not-enumerated` for a twin), so an environment or don't-care bits written into a claim cannot narrow it unseen.

**Row 5c, the sweep (slice K4, implemented).** The harness is `hw_proof::sweep`
(the engine: it needs the miter internals and sits next to `mutate.rs`; no new crate,
no third-party dependency). `conform` obtains each brick's claims by calling the
brick's own `prove` with an engine closure that sweeps instead of generating (the
same probe as row 5b), so a brick cannot sweep a different set of claims from the
one in its receipt, and each parameter set's claims must run on the netlist
`build(params)` returns (`sweep-not-run` otherwise). Decisions and where they depart
from 2.8:

* **Every registered parameter set is swept, real and twin alike**, with the SAT
  miter, so the real instance is swept in full by SAT (2.8 item 3). Where a claim is
  small enough to enumerate (a deterministic work count of at most 2^20,
  `SweepConfig::enum_work_cap`; no clock), the enumeration is also run on every mutant,
  **netlist against the concrete specification**, and must agree with the SAT verdict
  (`HW08` otherwise). The native cross-check of VER18 7.5 is not part of the per-mutant
  work and not of the count: it compares two forms of the specification and never reads
  the netlist, so it is done once, over the whole domain, in the receipt's `exhaustive`
  row for the unmutated design. On the real 640 x 480
  `vga-timing` instance (21 AIG input bits, 524 mutants) the enumeration at a 2^24 cap
  cost 69 s in a release build against half a second for all the SAT solves, so the
  real instance is SAT alone and the twins carry the enumerated sweep, as 2.8 says. A
  real instance that cannot be swept (a catalogue over 65,536 edits, a budget
  `Unknown`) is `sweep-not-run`: it is not validated at that size.
* **Every claim the engine can run is run on every mutant**: the `comb-equiv` and
  `step-equiv` miters (they compare every output and every next-state bit) and the
  `reset`, `invariant` and `bmc` claims (`hw_proof::sweep::check_claims`; a step claim
  whose `Env` excludes reset cannot see a reset fault, and the reset claim kills it). A
  mutant that fails any of them is killed. `refine` and the second form of `reset`
  cannot be run on a mutant; they are named in the notes, and while one is present no
  mutant is called equivalent (it is a survivor, `unexplained`).
* **What "equivalent" says.** For each distinct constraint set among the miter claims
  (deduplicated by the structural digest of the `Env` cone and the `Inv` conjunct set,
  not by id; an unconstrained claim stands for all of them) a miter
  mutant-versus-original, with those predicates as constraints, must be UNSAT and its
  DRAT certificate accepted by `drat-check`. What that establishes is **one-step
  equality on the constrained points**: on every input satisfying `Env` and every state
  satisfying `Inv`, the same outputs and the same next state. It does not say the mutant
  keeps `Inv` from reset; the invariant and reset claims, run on the mutant, say that.
  The label is `hw_proof::sweep::LABEL_EQUIVALENT` (SAT-miter, DRAT checked by
  `drat-check`; assumes the encoder and the checker).
* **Two scopes, and only one is a non-event.** `Everywhere` (no constraint used: a
  redundant gate) is the only equivalent that leaves the score's denominator. An
  equivalent **only under `Env`/`Inv`** says the claims are narrower than the design at
  that cell; it stays in the denominator, so the score is below 100%, and `conform`
  fails it as `sweep-constrained-equivalent` unless the brick states, for that
  parameter set, an expected **count and a reason** through the required
  `BrickProof::constrained_equivalents(params) -> Option<(usize, String)>` hook (no
  default, as for `time_dependent`). The count pins the waiver: a different observed
  count, an empty reason, or a statement made when the observed count is 0 (a stale
  waiver) fails too. Otherwise a
  claim narrowed to one input point would make nearly every mutant "equivalent" and the
  score 100% of almost nothing. The current bricks (`ripple-adder`, `vga-timing` and all
  its twins) have none and give no justification.
* **What "no survivor" does and does not say.** Since both the original and the mutant
  equal the specification under the same constraints whenever every miter claim holds,
  the engine's own check cannot leave a *live* mutant: a `sweep-survivor` is a budget
  `Unknown` on the check or the miter, a checker limit, an import failure, the aggregate
  conflict budget spent, an `HW08` disagreement, or (with `sweep_with`) a caller's weaker
  check. **The survivor gate alone says only that the claims hold and the solver
  finished.** The information is in the kill count (every report prints `killed of total`
  next to the score) and in the constrained-equivalent count, which row 5c gates. The
  miter is the explicit, checkable form of the transitivity step, not an extra
  assumption.
* **The enumeration cross-check is counted and printed** (`enumeration cross-check: k of
  n comb/step (claim, mutant) pairs enumerated ..., over r of m mutants run`; each such
  enumeration is netlist against concrete specification, the VER18 7.5 native check being
  done once, in the receipt row; the
  reset, invariant and bmc pairs are never enumerated and are not in the count). A twin
  whose sweep was not enumerated in full, or was cut off by the aggregate budget before
  every mutant ran, is `sweep-not-enumerated`; the real instance need not be enumerated, except the one real set of a brick that declares no size parameter, which is held to the twin's enumerated sweep (B1a round 3).
* **Mutation score** = killed / (total - equivalent everywhere), per catalogue name
  (`Sibling`, `MuxSwap`, `FlopSibling`, `ResetNetwork`, `Invert`, `Stuck`) and overall,
  printed as `conform` notes with `killed of total`. The catalogue is restricted to the
  cone of the compared bits (`mutate.rs`), and the whole-reset-network edit is added;
  `SpecFlip` is a specification-side control, not a netlist edit, and `Identity` is the
  control the sweep starts with (the unmutated design must pass). A sweep with no mutant
  fails closed.
* **An aggregate budget**, `SweepConfig::max_total_conflicts` (2^24 by default, ceiling
  2^28; the largest measured sweep spends about 32,000), counted from the solver's
  conflict counts the moment each solve ends, including a solve that ends in no verdict:
  once the spent count reaches the budget, every remaining mutant is an `undecided`
  survivor (a budget of 0 decides nothing).
* Measured at K4 (release build / debug build): the whole `conform` run is about 3 s
  / 30 s; the sweep is 524 mutants on the real `vga-timing` instance and 126 to 147 on
  each twin, with no survivor and none equivalent only under `Env`/`Inv`; `ripple-adder`
  has 46 (twin) and 92 (real). Solver conflicts of a whole sweep: about 32,000 for the real
  `vga-timing` instance, 15,800 for the Ingot-4 ALU, 1,000 for the twins.

**Registration is directory-driven** through one generated, sorted index per
crate (the first of the two options in 3.2): `brick-models/src/models/mod.rs` has
one `pub mod <file>;` line per model file and `brick-proofs/src/bricks/mod.rs` has
one `pub mod <file>;` line and one registry line per brick file; `brick-proofs
index` rewrites both from the directory listing and `index --check` (also a
`conform` precondition) fails when the directory and the index differ as **sets**
(order is not compared). `.gitattributes` marks both index files `merge=union`,
so two branches that add a brick, even at the same place in the index, merge
without a conflict; the merge test runs real `git merge` on a copy of the layout
with two dummy bricks. (Whether the hosted merge button honours `merge=union` is
not verified here; a conflict there is resolved by running `brick-proofs index`.)

**`conform --chip <lock>`.** It reads the chip's `bricks.lock` with `brick-kit`
and, for each line, checks (in this order) the line against the registry (step
0), the module digest, the brick's receipt and claim (steps 1 and 2), and that
the brick passes `conform` itself. The module digest in step 1 is a **closure the
chip's proofs program supplies** (it rebuilds the chip); the command line has no
chip netlist, so it resolves each module against the brick's own registered
module and says so. A chip that inlines the brick has no module of that name and
fails step 1 with `module-missing`.

**Merge-base table.** `conform --versions-base <file>` feeds `check_transition`
the table at the merge base (the "K3's CI" of 2.2). `conform --versions-base-git <ref>`
asks git for it: the merge base of `<ref>` and `HEAD`, and `brick-versions.lock` as of
that commit. The BUILD line runs it with `origin/main` (the same line in `BUILD` and
`BUILD_windows`, because the build tool runs `sh -c` and `cmd /C`). When git cannot
say, the rule is printed as `pending` with the reason, never as a pass: `<ref>` is
not fetched (a shallow shard checkout has no `refs/remotes/origin/main`), the history
does not reach a merge base, or the file does not exist at the merge base (the change
that adds it). Otherwise it is enforced: `lock-transition`. Both flags are optional;
without either the check is skipped, and said to be skipped. When `HEAD` is itself
in `<ref>` (nothing to compare) it prints `pending: base equals head`.

**What the bump rule enforces today, honestly.** CI shards check out with depth 1
and no `origin/main`, so on a shard the rule is reported `pending` and enforced
nowhere: it is enforced **only where a merge base is available** (a local run, or a
job with full history). `--require-versions-base` turns every `pending` of the rule
into a failure (`FAIL bump-rule-undecided`, exit 1); it is not in the BUILD line, so
shards still pass. A workflow job with full history would enforce it with
`cd code/programs/rust/brick-proofs && cargo run --locked -q -- conform --require-versions-base --versions-base-git origin/main`.

---

## 3. Crate layout

### 3.1 Recommendation

`hnl-builder` keeps **only `NetlistBuilder`**. Its `datapath` module is
**deleted**, and whole files move, with no splitting of any file:

| Crate | Kind | Contents | Depends on |
|---|---|---|---|
| `hnl-builder` | existing, slimmed | `NetlistBuilder` (`builder.rs`) only | `gate-netlist-format` |
| `hnl-bricks-comb` | new | `datapath/arith.rs` and `datapath/select.rs` as they are (adders, incrementer, decrementer, subtractor, equal, is-zero, constant compare, `mux_tree`, `decoder`), with `clog2` and the constants (`MAX_DECODER_BITS`, `MAX_PORTS`) from `datapath/mod.rs`. New: `bcd-adjust`, `onehot-encode`, later `alu-slice`, `flags-unit`, lookahead, barrel shifter, multiplier, divider | `hnl-builder` |
| `hnl-bricks-mem` | new | `datapath/seq.rs` as it is (`register`, `regfile`, `up_counter`, `stack`). New: `rom-image`, `ram-flops`, the `sync1` register of the two cuts, `pc-counter`, `fifo` | `hnl-builder`, `hnl-bricks-comb` |
| `hnl-bricks-io` | new | `port-latch`, `input-sync`, `gpio`, `shift-register`, `timer`, `clock-enable-div`, `edge-detect`, `debounce`, `pwm`, `uart-tx`, `uart-rx`, `spi-master`, `watchdog`, `reset-sync`, `vga-timing` | `hnl-builder`, `hnl-bricks-comb`, `hnl-bricks-mem` (B14 `vga-timing` needs only the first two: its counters own their registers) |
| `hnl-bricks-bus` | new | `port-decoder`, `mmio-decoder`, `cbus4` monitor, `rom-port-chip`, `ram-reg-chip`, later `bus-mux8`, `seq-fsm`, `decode-pla`, `irq-controller`, `bus-sync` | all of the above |
| `brick-kit` | new, pure library | `BrickKey`, params and slug canonicalisation, collision and injectivity tests, lock and `brick-claim` parsing and checking (bytes in, verdict out; no filesystem), `claim-sha`, the `brick-versions.lock` test | `hw-proof` (receipt types) |
| `brick-models` | new, pure library | independent reference models (native and `BvDomain`) and behavioural oracles, **one file per brick** | `hw-proof` (for `BvDomain`); **no** builder crate |
| `programs/rust/brick-proofs` | new program, **also a library** | `gen`/`check`, `check-lock`, `conform`, `sweep`, `index`; the only crate that touches files (narrow capabilities). Its library target is what chips depend on (2.5) | everything above |

Dependency direction in one line: **`gate-netlist-format` <- `hnl-builder` <-
`hnl-bricks-comb` <- `hnl-bricks-mem` <- `hnl-bricks-io` <- `hnl-bricks-bus` <-
chip crates**, with `brick-models`, `brick-kit` and `hw-proof` on a separate
branch that only `brick-proofs` joins. No kit crate names a chip (ING00 9.3a).
`seq.rs` imports from `arith.rs` and `select.rs` today, which is why `mem` sits
above `comb`; a cycle between families is a design error.

### 3.2 Why this and not the alternatives

* **Leave `datapath` in `hnl-builder`.** Cheapest now, but the builder would
  carry the whole catalogue and every brick PR would touch one crate's README,
  coverage and changelog. Rejected.
* **A crate per brick.** Forty crates each with BUILD, README, CHANGELOG,
  capabilities and analyzer certificate is a heavy tax for a full adder.
  Rejected.
* **Families, whole files moved.** Moving whole files means no function is
  edited, so the review is "did every line move" and the receipts decide the
  rest (3.3). The families follow *who uses them*. The first split is
  deliberately coarse; a family splits later with the same recipe.
* **Models outside the builders**, so independence is by construction (2.7).
* **One proofs program, one receipt per brick, one source file per brick** in
  `brick-models` and `brick-proofs`, with registration driven by the directory
  (K3 chooses between a sorted one-line-per-brick generated index that
  `brick-proofs index` rewrites and a scan of `src/bricks/`), and one
  `CHANGELOG.d/` shard per slice. The requirement is the outcome: **adding a
  brick edits no shared file except lines that merge cleanly**, so two brick PRs
  in CI do not collide. (The earlier claim that waves touch "disjoint crates" was
  wrong: all bricks of a family share a crate; this is what makes them parallel
  anyway.)

### 3.3 Migration of chip crates without breaking their proofs

The invariant: **moving a builder must not change one netlist byte.** The
migration is *checked by the receipts it must not disturb*, because every row
carries `module-sha`.

**Why the hashes cannot change.** A module's name is a pure function of its
parameters (`regfile_16x4_r1w2`, `stack_d3_w12`), and the HNLF identity is the
SHA-256 of the flat file, which contains the top module's name and the cells
but **no crate path and no Rust symbol**. Moving `seq.rs` from `hnl-builder` to
`hnl-bricks-mem` therefore leaves every module name, cell, net and hash
untouched. If it does not, the receipts say so.

**Slice K2 (the split), exactly:**

1. Create `hnl-bricks-comb` and `hnl-bricks-mem`; move `arith.rs`, `select.rs`
   (plus `clog2` and the constants) and `seq.rs` whole, with their tests and
   examples (`tests/test_arith.rs`, `test_select.rs`, `test_seq.rs`,
   `hostile_arith.rs`, the examples `cell_counts.rs` and `worst_case.rs`, and the
   datapath-using parts of the other hostile tests).
2. Delete `hnl-builder::datapath` and its `pub mod` line in `lib.rs`.
3. Fix the imports at every user: `ingot4-netlist` (`alu.rs`, `top.rs`,
   `regs.rs`, `stack.rs`, and the two tests `test_integration.rs`,
   `test_decoder.rs`), `ingot4-proofs` (the three files that import it), and
   `hnl-flat/tests/hnl_common/mod.rs`; add the new crates to those crates'
   `Cargo.toml` and BUILD files in leaf-to-root order (repository lesson on BUILD
   dependencies; Rust workspace: `cargo build --workspace` to catch missing
   exports).
4. **Acceptance:** `ingot4-proofs check`, `check-cpu` and `check-evidence` pass
   with `receipts/*.txt` and `evidence/hw-claims.json` **byte-identical**, and the
   `hnl-verilog` golden files pass unchanged.

No shim crate and no re-export: the old path simply stops existing, and the
compiler finds every user. A slice either moves code (hash-identical) or changes
it, never both.

**After the split**, a brick that gets its own claim is *pinned* from a chip's
`bricks.lock` (2.5), and the chip's program stops re-running that claim's rows.
**The chip's existing evidence ids stay**: `gate/ingot4/regfile-16x4/*` and
`gate/ingot4/stack-*/*` remain, emitted as `brick-cite` rows, so
`evidence/hw-claims.json`, the assurance report and `assumptions/ingot4-ids.
proposed.json` keep working. **Retiring the old chip-scoped ids is a separate
change that the owner approves** (owner questions, section 8); this document
keeps them. Chip-specific blocks (`ingot4_alu`, `ingot4_decoder`, `acc_cy`) keep
their chip-scoped claims until a second consumer exists. `pc` is promoted to
`pc-counter` (4.1) because Ingot-4X needs the same thing; that promotion is a
slice that is *allowed* to change netlists and regenerate receipts, with
`check-cpu` green as acceptance.

---

## 4. The v1 catalogue

Ordering is by *need*, shared bricks first (section 7 turns it into slices).
Consumer tags: **4** = today's Ingot-4; **4X** = Ingot-4X (ING04) and its
memory chips; **4M** = Ingot-4M; **8** = Ingot-8 (ING01 section 3); **8M** =
Ingot-8M; **G1** = the GPU (GPU00). Each card gives *Params, Interface,
Contract, Oracle, Proof, Sabotage, Consumers*. "Rung" is what the real instance's
receipt will say. Every card obeys section 2: instance form to be citable, a
twin, a full sweep, a `contains` list where it composes (5.1). Names carry **no
chip name and no fixed width**; width is a parameter (`bcd-adjust` at `w=4`).

### 4.1 Memories, ports, decoders and small encoders (shared; built first)

**`rom-cut` (a contract, not a brick with a rung).**
A cut is the named boundary where the outside world (a ROM image, an external
EEPROM, a boot ROM) attaches. It is shipped as **a contract, a model and an
assumption id**: the contract says the attached memory is a *function of the
address* (output depends only on the current address; for the `sync1` form, the
registered address) and that the address reaches the cut unchanged and stable for
the access; the model is `rom-model` (an array of `2^addr_w` words as a function)
in `brick-models`; the assumption id (proposed `cut.rom.function-of-address`,
added to the VER13 catalogue in K1b) is what every chip's evidence cites. **A cut
has no rung**: there is nothing to prove about something that is not ours. The
only *brick* in the cut family is the **`sync1` register** (`read-reg`): the
address or data register of a synchronous read, a single registered bus of
`width` bits with its own small claim (twin and real exhaustive).
*Sabotage of `read-reg`:* captures one clock late; enable ignored.
*Consumers:* 4, 4X, 4M, 8, 8M.

**The contract is written once**, in
`code/programs/rust/brick-proofs/contracts/rom-cut.md` (B2). ING04 and ING07 point to it.

**`rom-image` (contents are a parameter).**
*Params:* `addr_w` (1..=16), `data_w` (1..=16), `image` (blob, 2.3), `read`.
*Interface:* `addr[addr_w]` (and `clk`, `en` for `sync1`) -> `data[data_w]`;
storage is a combinational case table inside the brick; **the module name carries
the image digest** (2.3).
*Contract:* `data == image[addr]`, and 0 beyond the image or for trimmed trailing
zeros.
*Oracle:* the image itself (`rom_model(image)`), plus the Verilog vote as an
independent reading of the same table.
*Proof:* **exhaustive over every address** (`addr_w <= 16`) for images that fit
the `MAX_ENUM_WORK` budget (2.9); a larger image is SAT against the table. This is
the one memory brick whose *contents* are checked, because the contents are part
of the hash. Rung `exhaustive`.
*Sabotage:* one image word changed; the top address bit ignored; an unlisted word
reading 1; two images that differ in one word must give different module names
(the injectivity test of 2.3).
*Consumers:* boot ROM (4M, 8M), FPGA profile (PF46 option B), 4001-like ROM when
on-die, `onehot-encode` tables, golden tests. A boot ROM is `rom-image` plus
software; the software is validated by lock-step, not by this brick.

**As built (B2, #21578).** Decisions the three cards above left open, and two changes to them.

* **Crate and dependency.** `rom-image` and `read-reg` are in `hnl-bricks-mem`. The builder
  computes the image digest itself with `coding_adventures_sha256` (builders may not depend on
  `brick-kit`, 3.1); a test in `brick-proofs` requires it to equal `brick_kit::blob::image_blob`.
* **`rom-image` params** are `addr_w`, `data_w`, `image`, `read` (`async` or `sync1`); the depth
  is `2^addr_w`, so `addr_w` is the depth key 2.3 asks for. The module name is
  `rom_image_a<addr_w>_d<data_w>_<read>_<12 hex>`. An image longer than `2^addr_w` words, or a word
  wider than `data_w`, is a typed error. The table is a shared decision diagram of `MUX2` cells,
  capped at 32,768 distinct nodes (`ROM_MAX_NODES`); a larger one is refused, not truncated: a ROM
  that size belongs behind `rom-cut`.
* **`sync1` registers the address** (a `read-reg`), then reads the table. `rst`, not on the card,
  clears the address, so after reset `data = image[0]`. `rom-image`'s ports for `sync1` are
  `clk rst en addr -> data`.
* **Registered sets.** `rom-image` is one brick with one kind (`comb`), so only `read=async` is
  registered: real `addr_w=8;data_w=8` and twin `addr_w=3;data_w=4`, each with a fixed image
  written in the brick file. `read=sync1` is built and simulated but cannot be cited. The proofs
  program can build only registered images (a digest cannot be inverted).
* **`read-reg`.** Params `width` (1 to 16); ports `clk rst en d -> q`, with `rst` added for the
  reset row (2.2). Real `width=8`, twin `width=3`.
* **`read-reg` sabotage.** "Captures one clock late" needs one more flip-flop than the netlist
  has, so it cannot be a model sabotage over the netlist's state. It is a netlist mutant in
  `tests/test_rom.rs`, rejected by co-simulation (`tested`). The model sabotages are enable
  ignored, reset missing and read-through.
* **Vote.** `hnl-verilog-votes` has one `rom-image` entry, the real registered instance, whose
  gold model is a Verilog `case` table written from the image (not from the netlist). K5, the
  general votes hook for bricks, is still pending.
* **Ids.** `cut.rom.function-of-address` stays **proposed**. ING04 and ING07 keep
  `gate.memory.external-rom-combinational` (ING00 6.2) for the chip's timing; `rom-cut.md` says how
  the two relate.

**`sram-port` + `ram-model` (the RAM contract; no rung).**
Like `rom-cut`: **a contract, a model and an assumption id** (proposed
`cut.sram.contract`), no rung. *Params of the contract:* `addr_w`, `data_w`,
`ports` (`1rw`, `1r1w`), `read` (`async`, `sync1`), `rw_collision` (`old`, `new`,
`undefined`: what a read at the address being written sees; `undefined` makes
"never happens" a proof obligation of the *user*, stated as a chip assumption).
*Contract:* writes take effect at the clock edge when `we`; a read returns the
last value written to that address, or the reset value if `init: zero` is
declared, otherwise **arbitrary** (a chip proof must not depend on it, M9);
`rw_collision` fixes the same-address-same-clock case.
`ram-model` is the **verification model**: a pure array model used by simulation,
lock-step and the checks of `ram-flops`. *Oracle for the model:* `block-ram`
(`packages/rust/block-ram`) as an independent behavioural implementation.
*Consumers:* 8, 8M (data RAM across the bus), 4M, G1 (lane local memory), and
every chip whose RAM sits in an SRAM macro (**the macro is outside our gates**;
only this contract is stated).

**`ram-flops` (RAM from flops, the small-size form).**
*Params:* those of the `sram-port` contract. **Cap: at most 1,024 state bits by
default** (`MAX_STATE_BITS = 1024`; for example 64x8 = 512 bits, 128x8 = 1,024);
a larger request returns a typed error, and raising the cap is an engine change
and an owner decision (section 8). Cell counts are measured with
`examples/cell_counts.rs` and written in the README, not assumed.
*Interface:* the `sram-port` interface, built from the `regfile` brick.
*Contract:* **refines `ram-model`** under the declared `rw_collision`.
*Oracle:* `ram-model`, cross-checked against `block-ram`; third oracle (2.7) is a
separately written per-word reference since no historical simulator covers it.
*Proof:* **monolithic over its own flattened module**: the whole flop array is in
the miter, because v1 has no memory abstraction (5.1). Twin (2x2 words)
exhaustive; real instance `step` claim by SAT under reset, with the `regfile`
brick listed under `contains` (informational, does not affect rank). Rung
`exhaustive` (twin) and `checked`.
*Sabotage:* write enable ignored; write to the wrong address; wrong version for
the declared `rw_collision`; one word's enable shared with its neighbour.
*Consumers:* the 4002-like chip (320 bits), small data RAM of 4M, FPGA profiles.
*Size note:* Ingot-8M's 256-byte SRAM (ING01 section 5.1) is **2,048 bits, over
the cap**: it must be a macro behind the `sram-port` contract, or the cap is
raised (owner question 4). The ING01 text said "256 B"; PF46 and this document
mean flops at 1,024 bits or fewer; the two are reconciled here.

**`port-latch`, `input-sync`, `gpio`.**
*Params:* `width` (1..=16), `readback`, `dir` (per-pin direction register).
*Interface:* `port-latch`: `clk rst we d` -> `q` (and `rd`); `input-sync`: `clk
rst pin_in` -> `q`, two flops per bit; `gpio`: `clk rst sel we reg_addr wdata` ->
`rdata`, `pin_out`, `pin_oe`, with `pin_in`.
*Contract:* output follows the last write, 0 after reset; the input is seen two
clocks late; `oe` low means input.
*Assumption (M11):* **two-valued model, ideal flops.** `input-sync` exists because
a real asynchronous pin can violate setup and hold; our semantics is two-valued
with ideal DFFs (VER18 section 3.6, the ideal-DFF assumption; the catalogue id is
confirmed in K1b, expected `gate.sequential.ideal-dff`) and a **new
clock-domain-crossing assumption id** (proposed
`gate.cdc.async-input-synchronised`) says the pin is treated as already
synchronous after two stages. The claim checks the *structure* (two flops, no
combinational path from pin to logic) and states the assumption; it does not
prove metastability resolution.
*Oracle:* a separately written port-file model; for the 4004 era the
`intel4004-simulator` port behaviour (`WRR`, `RDR`, `WMP`).
*Proof:* twin (`width=3`) exhaustive; real by `step` under reset. Rung
`exhaustive` and `checked`.
*Sabotage:* write enable inverted; reset missing; readback returns the pin; a
pin wired straight to logic (must fail the structural check of `input-sync`).
*Consumers:* 4001/4002-like chips, 8 (`OUT`), 4M, 8M, G1 (debug pins).

**As built (B4, #21580).** Decisions the card above left open, and two changes
to it.

* **`rst` on `input-sync`.** The interface is `clk rst pin_in -> q`, not
  `clk pin_in -> q`: a sequential claim needs a reset row (2.2). `rst` is
  asynchronous and clears both stages. Two stages is not a parameter.
* **`port-latch`.** Params `width`, `readback`. `rd` exists only when
  `readback = 1` and is the same wires as `q` (it reads the latch).
* **`gpio`.** Params `width`, `dir` (the card's `readback` does not apply: its
  registers are always readable). `reg_addr` is 2 bits: 0 OUT, 1 DIR, 2 IN
  (read only), 3 reserved (reads 0, writes ignored). `rdata` depends on
  `reg_addr` only; `sel` qualifies writes. `pin_oe = DIR` (0 is input, the reset
  value); with `dir = 0` `pin_oe` is all ones and address 1 reads 0. IN is always
  the synchronised pin, whatever the direction.
* **Registered sets.** `port-latch` (with `readback=1`) and `input-sync`: real
  `width=4`, twin `width=3`. `gpio` (with `dir=1`): real `width=4` and `width=3`,
  twin `width=2` (17 free bits, so the sweep enumerates it, 2.9). `readback=0` and
  `dir=0` are simulated but not registered, so they cannot be cited. `gpio`
  `width=4` has 29 free bits, past the 24-bit enumeration bound: it is `checked`
  only, the other two sets also `exhaustive`.
* **No invariant and no 2.10 pattern.** Every state is legal, so the `miter` row
  is from every state and the bricks do not declare `time_dependent`.
* **Structural check.** `brick-proofs` `kit::check_synchronised_input` runs
  inside `prove` for `input-sync` and `gpio` (so `gen`, `check` and `conform`
  fail on it): each pin bit is the `D` of exactly one flop and read by nothing
  else, and that flop's `Q` is the `D` of exactly one other flop and read by
  nothing else. The general chip-level lint of section 6 item 8 is not built.
* **Sabotage.** Model sabotage only, in the receipts' sense; netlist mutants are
  unit tests (`tests/test_ports.rs`). The K4 sweep is still pending.
* **4004 replay** (`tests/test_ports_4004.rs`) is `tested`, not a claim.

**`port-decoder` and `mmio-decoder`.**
*Params:* `addr_w` (1..=16), `table` (blob: `(base, size, select)` records,
naturally aligned power-of-two sizes; `port-decoder` is the one-entry-per-port
case with `addr_w <= 8`). The module name carries the table digest (2.3).
*Interface:* `addr`, `en` -> `sel[n]`, `hit`.
*Contract, three properties, each its own claim over the same netlist:*
(1) **total and exact**: `sel[i]` is high exactly for the addresses of entry `i`
(and none otherwise), so every address selects at most one device;
(2) **disjoint**: at most one `sel` is high; (3) **`hit == OR(sel)`**. The builder
rejects an overlapping or misaligned table with a typed error, so a bad table
cannot produce a netlist.
*Oracle:* a sorted-interval lookup written independently.
*Proof:* exhaustive over **all `2^addr_w` addresses** within the work budget (2.9);
wider tables by SAT. Rung `exhaustive` where it fits, which is rare and strong.
*Sabotage:* two entries overlapping (builder must refuse; a mutant netlist with
shared decode must be caught); off-by-one on a range end; `en` ignored; `hit`
computed from the wrong subset.
*Consumers:* 8M and 4M port space, MMIO for later RV32 MCUs, chip select inside
`rom-port-chip` and `ram-reg-chip` (4X).

**`shift-register`.**
*Params:* `width` (1..=16), `dir` (`left`, `right`), `ser_in`, `par_in`, `par_out`.
*Interface:* `clk rst en load ser_in d` -> `q`, `ser_out`.
*Contract:* shifts one place per enabled clock; `load` beats shift; after `w`
shifts the serial input appears at `q`.
*Oracle:* a `Vec<bool>` model; for the 10-bit serial-in parallel-out part of the
MCS-4 family, the datasheet behaviour cross-checked against a second written
model. (Width is a parameter: the 4003-like instance is `width=10`; the name has
no chip in it.)
*Proof:* exhaustive for `width <= 10` (state plus inputs fit the budget), so the
**10-bit instance is fully exhaustive on the real instance**. Rung `exhaustive`.
*Sabotage:* direction swapped; load and shift both applied; `ser_out` from the
wrong bit.
*Consumers:* 4X (as the 10-bit parallel-output register), UART, SPI.

**`pc-counter`.** *Params:* `width` (1..=16). *Interface:* `load_val load en clk
rst` -> `q`, `next`. *Contract:* load beats count; reset to 0. Promoted from
`ingot4_pc_w8/w12` (ING04 needs the same counter); a slice that regenerates
`ingot4` receipts (3.3). *Oracle:* the `u64` modular counter. *Proof:* twin
exhaustive, real SAT under reset (as today's `pc` claims). *Sabotage:* load and
count both applied; wrap width off by one. *Consumers:* 4, 4X.

**`bcd-adjust` (`w=4`).** *Interface:* `acc[w] cy` -> `acc'[w] cy'`. *Contract:* if
`acc > 9` or `cy`, add 6; carry as the 4004 DAA defines. *Oracle:*
`intel4004-simulator` DAA plus a separately written decimal-adjust function.
*Proof:* 5 input bits: exhaustive. *Sabotage:* adds 6 at `acc = 9`; ignores `cy`.
*Consumers:* 4X.

**`onehot-encode`.** *Params:* `in_w` (1..=16), `out_w`, `invalid` (the code for
"not exactly one bit set"). *Contract:* index of the single set bit, else
`invalid`. (The 4004 KBP table is `in_w=4, out_w=4, invalid=15` with the chip's
own mapping on top, which stays chip-local; the brick has no chip name.)
*Oracle:* a loop over bit positions. *Proof:* exhaustive. *Sabotage:* two-bit input
returns the lower index; zero input returns 0. *Consumers:* 4X.

### 4.2 Timing, serial and housekeeping peripherals (microcontrollers)

All brick claims here are **monolithic over the brick's own module**; where a
brick uses another (the `timer` uses `up_counter`), that is a `contains` entry
(5.1), not a citation that reduces the work.

**`timer`.** *Params:* `cnt_w` (1..=16), `pre_w` (0..=16), `reload`, `compare`.
*Interface:* `clk rst en`, `wr_cnt`, `wdata`, `cmp` -> `cnt`, `overflow`, `match`,
sticky `flag`, input `clear_flag`. *Contract:* the counter increments every
`2^pre_w` enabled clocks; at wrap (or at `cmp`) `flag` sets and stays until
`clear_flag`; **when the set event and `clear_flag` arrive in the same clock, set
wins** (an overflow is never lost); `wr_cnt` and an increment in one clock:
write wins; reset state `cnt = 0, flag = 0`. The control register (enable,
reload mode) is a `port-latch`, which is why the timer is sequenced after
`port-latch` (7.2) and lists it under `contains`.
*Oracle:* a counter machine written separately (`u64` with explicit prescaler and
flag variables).
*Proof:* twin (`cnt_w=4, pre_w=2`) exhaustive over all states; real by `step`
under reset with the invariant "prescaler count `< 2^pre_w`". Rung `exhaustive`
and `checked`.
*Sabotage:* terminal value off by one; flag not sticky; prescaler wraps early;
`clear_flag` beats the set event; write and increment both applied.
*Consumers:* 8M, 4M.

**`clock-enable-div` (generalising a baud generator).** *Params:* `div_w`.
*Interface:* `clk rst`, `div` -> `tick` (one-clock pulse every `div` clocks;
`div = 0` defined as "never"). *Oracle:* modular counter. *Proof:* twin exhaustive,
real `step` plus invariant "count `< div`". *Sabotage:* period one too long;
pulse two clocks wide. *Consumers:* UART, SPI, `debounce`, `pwm`, `watchdog`.

**`edge-detect`.** *Params:* `edge` (`rising`, `falling`, `both`). *Interface:*
`clk rst d` -> `pulse`. One flop, exhaustive. *Sabotage:* wrong edge; pulse held
two clocks. *Consumers:* UART receive start, buttons.

**`debounce`.** *Params:* `cnt_w`. *Interface:* `clk rst tick d` -> `q`: `q`
changes only after `d` has been stable for `2^cnt_w` ticks. Oracle: a separately
written stability counter. Twin exhaustive, real `step` plus invariant.
*Sabotage:* counter not reset on a glitch; threshold off by one.

**`pwm`.** *Params:* `cnt_w`. *Interface:* `clk rst duty` -> `out`. `out` is high
for `duty` of `2^cnt_w` clocks. Oracle: closed form. Twin exhaustive.
*Sabotage:* `duty = 0` still pulses; `duty` full never low.

**`uart-tx`, `uart-rx` (8N1).** *Params:* `oversample` (1 for v1).
*Interface:* `uart-tx`: `clk rst`, `start`, `data[8]`, `tick` -> `txd`, `busy`;
`uart-rx`: `clk rst rxd tick` -> `data[8]`, `valid`, `frame_err`; `tick` comes from
`clock-enable-div`.
*Contract:* a byte is start bit 0, 8 data bits LSB first, stop bit 1, each one
bit time long. **`uart-rx` has its own phase counter that restarts on the start
edge** (found by `edge-detect`): it does not free-run from the baud tick, so it
samples each bit in the middle of *that frame's* bit window regardless of when
the start edge arrived; `frame_err` is set when the stop bit samples 0; `valid`
pulses exactly once per byte.
*Oracle (no historical simulator):* a closed-form waveform generator (a byte and
a bit time to the exact `txd` sequence) **and** a separately written receiver
state machine: two methods, as 2.7 requires.
*Proof (the 2.10 pattern, weakest reported):* (1) the netlist equals the small
spec machine from every state (`step`; twin exhaustive, real SAT, invariants:
bit counter in range, shift register consistent); (2) the spec machine alone,
checked over **all 256 bytes** at two bit times, produces start, data, stop and
the right lengths (`exhaustive`); (3) a from-reset pin simulation of the whole
frame and a `uart-tx` into `uart-rx` loopback (`tested`, recorded in `conform`,
not a receipt row). The report prints the weakest: `tested` for the pin-level
and loopback parts. Nothing is labelled `bounded(N)`.
*Sabotage:* stop bit omitted; MSB first; bit time one too long; receiver samples
at the edge; receiver phase not restarted on the start edge (the case that
misaligns a frame arriving mid-tick); `valid` held two clocks.
*Consumers:* 8M (console and loader), 4M later.

**`spi-master`, `watchdog`, `reset-sync`.** `spi-master`: mode 0, 8 bits,
`clock-enable-div` clock, oracle a separately written bit-bang model plus the
2.10 pattern; sabotage CPOL swapped, MISO sampled on the wrong edge.
`watchdog`: counter that raises `reset_req` unless a two-value key sequence is
written in order; oracle a state machine; sabotage: the first key alone clears
it. `reset-sync`: asynchronous assert, synchronous release over `stages` flops;
**same two-valued assumption as `input-sync`** (ideal flops plus
`gate.cdc.async-input-synchronised`), proving the *structure* (only the release
path is registered; assert reaches every flop) and reset behaviour by `step`;
sabotage: release asynchronous. A power-on counter (`por`) is **dropped from v1**:
the model has no analogue of a supply ramp, so a "proved" power-on circuit would
be vacuous; a reset-stretch counter is `clock-enable-div` plus a flop and needs no
brick of its own. *Consumers:* `spi-master` and `watchdog` 8M later;
`reset-sync` every MCU and tapeout wrapper.

**`fifo`, `irq-controller` (later).** `fifo`: depth and width, full/empty flags,
oracle a `VecDeque` model, invariant "occupancy <= depth", sabotage: full flag one
entry late. `irq-controller`: single line, then vectored with priority and masking;
needed from Ingot-80 on, **not** by the first MCUs.

### 4.3 The Ingot-4X memory-chip set

The MCS-4-style chips are bricks whose **slave interface is `cbus4`**, the bus
defined in ING04 section 5.2: a single clock and a *combinational* `rdata`.
**All phase logic lives in a Level 2 adapter, `nibble-bus-adapter`, which a later
spec, ING06, owns.** This document does not define phase strobes; an earlier
draft that did is withdrawn (it would have forked the interface ING04 owns).

**`cbus4` (the interface brick).** *Signals:* exactly those of ING04 section 5.2
(not repeated here; ING04 owns their meaning). *What ING05 owns:* the
**protocol monitor** (a checker usable in simulation and as a proof property:
a slave must answer combinationally, hold `rdata` function-of-inputs, and never
let `rdata` combinationally reach an address or strobe output), the **claim**
that `rom-port-chip` and `ram-reg-chip` satisfy it, and the slices. *Oracle:*
`intel4004-simulator`'s ROM/RAM/port behaviour replayed through the monitor
(ING04 owns the oracle ledger). *Proof:* the monitor as a `Pred` over the
slaves' netlists (`step` claim under reset, `checked`); twin exhaustive.
*Sabotage:* a slave that registers `rdata` (violates the combinational rule); a
slave whose `rdata` depends on a strobe it drives. *Consumers:* 4X, 4M.

**`rom-port-chip` (4001-like).** *Params:* contents (`rom-image` blob, or a `rom-cut`
at `addr_w=8, data_w=8`), `port_mode` (`in`, `out`, `bidir`). *Contract:* behind
`cbus4`, answers the addressed ROM byte and exposes a 4-bit I/O port with `WRR`
and `RDR` semantics (selection per ING04 section 5.2). *Oracle:*
`intel4004-simulator` ROM and ROM-port behaviour. *Proof:* **monolithic over the
chip module**, with `rom-image`/`rom-cut`, `port-latch`, `port-decoder` listed
under `contains` (informational); twin with `addr_w=2`; the `cbus4` claim.
*Sabotage:* port written on `RDR`; byte order swapped; select compared on too few
bits.

**`ram-reg-chip` (4002-like).** *Params:* `regs=4`, `chars=16`, `status=4`,
`chip_select` in {`Any`, `Id(n)`}. *Contract:* 4 registers x 16 data nibbles plus
4 registers x 4 status nibbles (320 bits, within the 1,024-bit cap); `WRM`/`RDM`/
`WMP`/`WRn`/`RDn` semantics; the 4-bit output port holds the last `WMP`.
*Oracle:* `intel4004-simulator`'s RAM model. *Proof:* monolithic over the chip
module (`ram-flops`, `port-latch` under `contains`); twin 2 registers x 2
characters; the `cbus4` claim. *Sabotage:* status aliased onto data; write to the
wrong register; `Id(n)` compared on too few bits.

**Shift register of the family:** an instance of `shift-register` at `width=10`
(4.1), not a separate brick.

### 4.4 The Ingot-8 set (owned by ING01 sections 3.4 and 3.6; kit side)

`alu-slice` (4-bit, generate/propagate), `flags-unit` (zero, sign, parity, carry),
`rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla` (decoder from the ISA table; the
module name carries the table digest, 2.3). Oracles: `intel8008-simulator` and
`intel8008-gatelevel`. Methods per ING01 3.7. This document records only the
kit-side obligations (claim, model in `brick-models`, sweep) so Ingot-8 cites
instead of re-proving.

### 4.5 The GPU set

**`vga-timing` (generic).** *Params:* `h_visible, h_front, h_sync, h_back`, the
same for `v_`, sync polarities (default 640x480@60: 640/16/96/48 and 480/10/2/33,
800 x 525 clocks per frame).
*Interface:* `clk rst` -> `h`, `v`, `hsync`, `vsync`, `active`, `line_end`,
`frame_end`; **a total next-state** (every state has a successor; no unreachable
dead state). *Contract text is owned by GPU00 section 7.5*; the brick, claims and
slice are ING05's. **G1's strobes, the `f`/hold signals, the 16-clock offset and
the lane mask stay chip-local in GPU00**; they are glue around this brick.
*Oracle:* a closed-form frame generator (sync run lengths and totals by
arithmetic, no counter) **and** a separately written state machine (two methods,
2.7).
*Proof (the 2.10 pattern):* (1) the netlist equals the spec machine from every
state (`step`; the twins with totals 6 x 3 and 5 x 5 are exhaustive over all
states, the real instance by SAT, with invariants `h < h_total`, `v < v_total`).
*Divergence recorded in B14:* the twins are not 8 x 4. With power-of-two totals the
invariant `h < 8 and v < 4` is true of every state, so no engine control (HW06) can
make it fail and the row cannot be emitted; non-power-of-two twins keep a real
invariant. A set whose two totals are *both* powers of two cannot be registered while the invariant is per brick, for the same reason. The third twin, `8 x 5` (`h` 3/1/4/0, `v` 2/1/1/1), has a power-of-two line with no back porch (the sync window ends at 2^3, the terminal count is all ones) and a front porch on both axes. A sixth model sabotage, `out-of-range-no-wrap`, is wrong only at a state the counters never reach from reset: the step claim under the invariant accepts it by design, so only the every-state claims are run for it (the brick's test shows the accepting half). Part 1 is `checked` for the real instance and `exhaustive` for the twins;
(2) the spec
machine alone yields the right sync run lengths and `800 x 525` totals
(`exhaustive` over the parameter grid it is small enough for, else `tested`);
(3) a from-reset pin simulation of two whole frames (`tested`). Weakest reported;
no `bounded(N)`. *Implemented as:* `conform` row 6b reports each part with its rung (`Rung`:
`tested` < `exhaustive` < `checked`) and the weakest, which for `vga-timing` is `tested`
(part 3). Part 2 is `exhaustive` over its stated domain only (11664 small parameter sets, line and frame totals up to 9, plus the four registered sets, and every state of each registered set healing within a line); parts 2 and 3 are not receipt rows. The `spec` digest of a `kind reset` receipt row
binds the model source and the initial state.
*Sabotage:* sync one clock wide; porches swapped; `active` off by one at the right
edge; `line_end` one clock early (on at the second to last clock, off at the last);
the next-state not total in one corner state; and (B14) a counter one past its total
that counts on instead of wrapping.
*Consumers:* G1.

**`ig1_mask` (formerly `mask-unit`) is not a v1 brick.** It is chip-local to GPU00
until a second consumer exists. **Lane datapaths** (adders, `alu-lookahead`,
per-lane `regfile`) are assembled by GPU00 from the `comb` and `mem` families.

### 4.6 Which consumer needs which brick

| Brick | 4 | 4X | 4M | 8 | 8M | G1 |
|---|---|---|---|---|---|---|
| `regfile`, `stack` (cited by Ingot-4) | x | x | x | x | x | x |
| adders, mux, decoder, register, counter (own claims; cited only in instance form) | | x | x | x | x | x |
| `rom-cut` contract, `rom-image` | x | x | x | x | x | |
| `sram-port` contract, `ram-model`, `ram-flops` | | x | x | x | x | x |
| `port-latch`, `gpio`, `input-sync` | | x | x | x | x | x |
| `port-decoder` / `mmio-decoder` | | x | x | x | x | |
| `shift-register` | | x (width 10) | x | | x | |
| `timer`, `clock-enable-div` | | | x | | x | |
| `uart-tx`, `uart-rx`, `edge-detect` | | | later | | x | |
| `debounce`, `pwm`, `spi-master`, `watchdog` | | | | | x (later) | |
| `reset-sync` | | | x | | x | x |
| `pc-counter`, `bcd-adjust`, `onehot-encode` | x (`pc`) | x | x | | | |
| `cbus4`, `rom-port-chip`, `ram-reg-chip` | | x | x | | | |
| `alu-slice`, `flags-unit`, `rotate-unit`, `bus-mux8`, `seq-fsm`, `decode-pla` | | | | x | x | |
| `irq-controller`, `fifo` | | | later | | later | |
| `vga-timing` | | | | | | x |

---

## 5. How bricks compose

### 5.1 What v1 really does: monolithic claims, recorded containment

An honest statement first. **`hw-proof` has no abstract-block substitution**
(VER18 section 10.1 lists it as later work) **and no memory abstraction**: a
register file or a flop RAM is bit-blasted whole, so a spec for a 16 x 4
register file is about as large as its netlist. Therefore, in v1:

* **Every brick claim is monolithic over its own flattened module**, including
  the submodules it instantiates. A brick built from other bricks (`ram-flops`
  from `regfile`, `rom-port-chip` from `rom-image`, `port-latch`,
  `port-decoder`) checks its own whole module; it does **not** "check only the
  glue".
* **Containment is recorded as `contains`** in the `brick-claim` line (a list of
  keys of the bricks whose module-as-top appears inside this one). `contains` is
  **informational and does not reduce rank**: it tells a reader and a tool which
  claims describe the same bytes, nothing more.
* **What citing buys in v1** is *evidence reuse and change detection*, not
  proof-size reduction: a chip that cites `regfile` stops re-running the
  regfile's own block rows (they are pinned, 2.5), keeps its whole-CPU `refine`
  monolithic as today, and learns at once, through the lock and
  `brick-versions.lock`, when the cited bytes change.

**Substitution is an engine slice, not an assumption.** Slice `SUB` (section 7)
adds abstract-block substitution to `hw-proof` per VER18 section 10.1 step 3
(`dom ? spec : fresh` outputs, with `dom` the cited claim's own `Env`/`Inv`
evaluated at the instance), and **validates it on Ingot-4 against the monolithic
verdict** (the two must agree, VER29 VQ4) before any brick claim or chip proof
depends on it. Until `SUB` has merged and agreed, no document may describe a
chip as "composed from proved bricks" (the VER18 section 10.1 rule stands).

### 5.2 What a chip must still check

A brick claim never covers the chip's own obligations. Even after `SUB`, each
chip checks, at chip level:

1. **Wiring.** Every port connected to the right signal, widths right, no floating
   input; all glue logic lives in a named glue module with its own claim (VER18
   condition 3).
2. **Brick assumptions discharged.** Every instance's actual inputs satisfy its
   `Env`, and its state satisfies `Inv` (typically via one all-state inductive
   chip invariant).
3. **Control.** Decode, sequencing, which brick operation is requested each
   clock: the chip's refinement against its ISA machine.
4. **Reset, including release and distribution.** Every chip flop reaches its
   documented state; **flops without a reset, and uninitialised RAM, start
   arbitrary** (the model assigns them any value and the proof must not depend on
   it); the reset is distributed to every flop and its release is orderly (via
   `reset-sync`).
5. **Timing contract.** Clocks per instruction, including any `READY` behaviour.
6. **Cut assumptions.** The ROM and RAM contracts and the external pins are stated
   as chip assumptions (`cut.rom.function-of-address`, `cut.sram.contract`,
   `gate.cdc.async-input-synchronised`), with a rung that never exceeds them.
   (Proposals only: the `cut.*` family is not in VER13's family list, so the
   owner must add it or the ids must be renamed before signing.)
7. **One clock domain.** A single clock, and **no clock driven by logic** (a
   structural lint over the flat netlist: every flop's clock pin is the
   top-level clock input).
8. **Every asynchronous pin passes through `input-sync`** (a structural lint: no
   path from a top-level asynchronous input to any flop but an `input-sync` or
   `reset-sync` flop).
9. **No combinational path from a cut's data input to its address or strobe
   outputs** (the VER18 section 5.6 cone rule, extended to `cbus4` `rdata` and to
   `sram-port` read data). A slave answering combinationally is legal; a master
   whose address depends combinationally on the data it just read forms a
   combinational loop through the outside world.
10. **Coverage walk.** Every module in the chip's flattened hierarchy is exactly
    one of: *cited* (a `brick-cite`), *chip-claimed* (a block claim of the chip),
    or *named glue* (a glue module with a claim). An uncovered module is a
    finding.
11. **Whole-chip invariants** that mention several bricks at once (for example
    "the stack pointer is never 3 and the PC is in range").
12. **After `SUB`:** substitution preserves port-level dependencies and
    acyclicity (a substituted spec has the same combinational dependency edges
    between ports as the cell netlist, so substitution cannot hide or create a
    loop), and **the spec used in the substituted netlist is digest-equal to the
    `spec` digest of the cited row**.

### 5.3 Composition inside the kit, honestly stated

A parameterised composition (a memory of `n` banks, an N-slice adder) is only as
strong as the instances checked. Slice composition (2.9) checks *this* N; the kit
does not claim "for all N". When a chip needs an N not in a receipt, its program
adds that instance to the brick's parameter list (a slice-sized change).

---

## 6. Microcontroller readiness

A microcontroller is a CPU core, program memory, data memory, peripherals, a
reset and clock path and, later, interrupts. With the kit it is assembly: every
part except the core is a brick with a claim, and the MCU's own proof is the
chip-level list of 5.2.

The owner has decided that **either microcontroller may come first and Ingot-8
will also be built**. All three are planned as consumers of the same shared
bricks; this document does not rank them. The consumers:

* **Ingot-4M**: Ingot-4X (ING04) plus the memory-chip bricks, **polled**.
* **Ingot-8** (ING01 section 3): the 8008-compatible core with RAM and ports.
* **Ingot-8M** (ING01 section 5.1): Ingot-8 plus on-chip peripherals on the port
  space.

### 6.1 The full set of bricks an MCU needs

| MCU part | Brick(s) | Ingot-4M | Ingot-8M | Notes |
|---|---|---|---|---|
| CPU core | Ingot-4X / Ingot-8 (chip crates) | x | x | The only chip-specific part |
| Program ROM | `rom-image` (on-die) or the `rom-cut` contract (external) | x | x | |
| Boot ROM | `rom-image` | optional | x | 16-64 bytes, software validated by lock-step |
| Data RAM | `ram-flops` (at most 1,024 bits) behind the `sram-port` contract | x (320 bits, `ram-reg-chip`) | x only if within the cap, else a macro | See the size note in 4.1 |
| GPIO / ports | `port-latch`, `gpio`, `input-sync` | x | x | The `OUT p` / `IN p` space on Ingot-8 |
| Port decoder | `port-decoder`, later `mmio-decoder` | x (select) | x | Total, disjoint, `hit == OR(sel)` |
| Timer | `timer`, `clock-enable-div` | x (polled flag) | x | No interrupt |
| Serial | `shift-register`, `edge-detect`, `uart-tx`, `uart-rx` | later | x | The demo: print over serial |
| Housekeeping | `debounce`, `pwm`, `spi-master` | | later | |
| Reset and clock | `reset-sync` | x | x | The clock source is outside the chip; no `por` brick (4.2) |
| Watchdog | `watchdog` | optional | optional | After the timer |
| Interrupts | `irq-controller` | later | later | Not in the first MCUs: polled keeps core proofs unchanged |
| Composition proof | MCU top module and 5.2 | x | x | Monolithic first, after `SUB` compared |

### 6.2 What each shared brick unlocks

The shared bricks unlock all three consumers, so the brick order (section 7) does
not depend on the MCU order.

| Brick | Unlocks |
|---|---|
| `rom-image`, `rom-cut` contract | Ingot-4X with a ROM chip; code memory of 4M, 8, 8M; both boot ROMs |
| `ram-flops`, `sram-port`/`ram-model` | Ingot-8 whole-chip proof (RAM contract); 4M data RAM; 8M SRAM |
| `port-latch`, `gpio` | the first visible output (blink); the 4001/4002-like ports |
| `port-decoder` | a second peripheral without re-proving the first, on every MCU |
| `timer` | a real wait instead of counting instructions |
| `shift-register` | the 10-bit parallel-output register and the UART |
| `uart-tx`, `uart-rx` | Ingot-8M's console and loader |
| `reset-sync` | the tapeout wrapper of any chip |

---

## 7. Slice plan

**Ownership of slices.** ING05 owns **every brick slice and the receipt format**.
ING04 section 13.2 and GPU00 slices S1 and S2 become *pointers to the ING05 slice
ids below* (K-numbers and B-numbers); they are not separate slices with separate
acceptance. The future Level 2 bus spec is **ING06**, not ING05.

One PR per slice. **Haiku** marks a mechanical slice with a precise recipe and a
mechanical acceptance test (a hash that must not change, a checklist a script
verifies), usable once K3's worked brick exists as the recipe. **Sonnet** marks a
design slice. Sizes are source plus test lines, rough. Every slice carries tests
at 95%+, literate headers, README and a `CHANGELOG.d/` shard, `/security-review`
before the push and `/babysit-pr` after.

**CI pacing.** At most **two PRs in CI at once**: the plan is waves of at most two
slices. A slice may be *written* while its predecessor is in CI but is *pushed*
only after the predecessor's files are on main if it depends on them. Because all
bricks of a family share one crate, parallel PRs are safe only through the layout
of 3.2: one source file per brick, one receipt per brick, directory-driven
registration, one changelog shard per slice. K3 is not done until a test adds two
dummy bricks in two branches and merges them without conflict.

### 7.1 Kit mechanisms

| # | Slice | Who | Size | Depends on | Acceptance |
|---|---|---|---|---|---|
| **K1b** | **hw-proof and report side of the brick claim** (issue #21567; **implemented**). Brick id family and chip token `brick` (the ING00 6.1 grammar amendment; **no `evidence-kinds.json` row**, see 2.2); the trailer (`brick`, `contract`) parsed in `hw-proof` **and** `hardware_receipts.rs`; the `brick-claim` line with `kind`, the `claim-sha` and the required-obligations check (`derive_claim`, `verify_claims`, `gen_brick`, `check_brick`); the `brick-cite` line grammar (no method, verdict or CNF); the manifest-chip rule amended; the **VER18 section 8.8.1 amendment** for pinned cross-file citations with the *pinned* versus *re-run* labels in the report; the spec digest over a list of model files (`Claim::with_model_files`; the single string stays); assumption ids `cut.rom.function-of-address`, `cut.sram.contract`, `gate.cdc.async-input-synchronised` as **proposals** in `ingot4-ids.proposed.json`. **The `cut.*` family is not in VER13's family list: the owner must add the family, or the ids must be renamed, before signing.** | Sonnet | L: 1,200 | this spec | Existing `ingot4-proofs check*` byte-identical; a fixture brick receipt and chip citing receipt round-trip through both parsers; every malformed trailer, `brick-claim` and `brick-cite` position rejected, never a panic; the `ca-assurance-report` fixture shows both labels |
| **K2** | **Crate split** (3.3): `hnl-bricks-comb`, `hnl-bricks-mem`, `datapath` deleted, imports fixed | Haiku | M: 500 moved, 200 edited | none (parallel with K1b) | `ingot4-proofs check`, `check-cpu`, `check-evidence` and the `hnl-verilog` goldens pass with **no receipt or golden file changed**; `cargo build --workspace` green; moved tests pass in the new crates |
| **K1a** | **`brick-kit` library** (issue #21569; **implemented** as the pure crate `brick-kit`, see the K1a amendments in 2.2, 2.3 and 2.5). **Re-scoped after K1b**, which already implements `brick-claim` parsing, the `claim-sha`, the required-obligations check and `derive_claim` in `hw_proof::brick` (reuse it; do not rewrite it). K1a is now: `BrickKey`, canonical params (2.3) built on `hw_proof::brick::canonical_params`, slug **collision check at registration**, blob encodings, module-name injectivity test harness, the `bricks.lock` reader (a citation-shaped line, read with `CiteLine::parse_with_verb`), the `brick-versions.lock` test (module-sha change without `vN` bump fails), and taking each brick's **kind and declared invariants from the registration** to compare with the claim | Sonnet | M: 700 | K1b (receipt types), K2 | Every failure of 2.5 steps 1-2 has a test; hostile lock corpora at every position; two bricks with equal slugs rejected; two blob variants build as two distinct modules; a claim whose kind or invariants differ from the registration is refused |
| **SUB** | **Abstract-block substitution in `hw-proof`** (VER18 10.1 step 3), including the 5.2 item 12 checks (dependency edges, acyclicity, digest-equal spec). **Validated on Ingot-4 against the monolithic verdict**; no brick or chip claim may depend on it until the verdicts agree | Sonnet | XL: 2,200 | K1b | Substituted `refine` of Ingot-4 agrees with `cpu.txt`'s monolithic verdict; a planted wrong spec is caught; conflicts of both runs printed side by side; the report still refuses to say "composed" for chips that have not yet run it |
| **K3** | **Template, `brick-proofs`, `conform`** (issue #21571; **implemented**, see the K3 amendment in 2.14). Skeletons of `brick-models` and `brick-proofs`, `prove(params)` registration (one file per brick, directory-driven), independence tests, `conform` and `conform --chip`, the worked brick (`ripple-adder` at `w=4` in instance form, twin `w=2`), the dummy-bricks merge test | Sonnet | L: 1,600 | K1a, K1b, K2 | `conform` passes the worked brick and **fails** five planted defects (model imports builder, missing control, missing contract, lock not pinned, required obligation missing) |
| **K4** | **Sweep harness** (issue #21572; **implemented** as `hw_proof::sweep` and conform row 5c; the named design sabotage stays `pending` as 5d). Generalise `ingot4-netlist/tests/test_sabotage.rs` `survivors`: every single-cell mutation, the equivalent-mutant proof (a DRAT-checked miter, under the claim's `Env`/`Inv` where it needs them, and then counted against the score), the full SAT sweep on the real instance, mutation score from `mutate.rs` catalogue names | Sonnet | M: 800 | K3 | Reproduces "ALU: 0 survivors"; a planted equivalent mutant is `equivalent` with a DRAT-checked proof (a mutant equivalent only under `Env`/`Inv` stays in the denominator and fails row 5c without a stated reason); a planted live mutant fails the gate |
| **K5** | **Votes for bricks.** A corpus hook; results recorded | Haiku | S: 250 | **K3** (so never in the same wave as K3) | The worked brick appears in the corpus; `check` regenerates; the existing 22 results unchanged |
| **K6** | **Warrant contract link** (2.11) | Sonnet | M: 600 | K3 and VER04w slice 4 (PR #21537) merged | `add_c` evaluates equal to both models on all inputs; a mutated contract rejected. Not started until the dependency merges |

### 7.2 Bricks, in dependency and sharing order

| # | Slice | Who | Size | Depends on | Acceptance |
|---|---|---|---|---|---|
| **B14** | **`vga-timing`** (generic, 4.5). Placed early on purpose: the owner asked for the GPU first | Sonnet | M: 900 | K3 | The three-part pattern of 2.10 with the weakest reported; twin exhaustive; all five sabotages rejected; next-state total |
| **B1a** | **Retro-claims, combinational** (issue #21576; **implemented**, see the B1a amendment below): `full-adder`, `ripple-adder` (w2, w4, w8), `incrementer`, `decrementer`, `subtractor`, `equal`, `is-zero`, `mux-tree`, `decoder`. Instance form only; no change to Ingot-4's inline calls (2.1) | Haiku | M: 1,000 | **K4** | Each passes `conform`; full real-instance sweeps; Ingot-4 receipts byte-identical |
| **B1b** | **Retro-claims, sequential, and the first citations:** `register`, `up-counter`, `regfile`, `stack`; move `regfile`/`stack` claims to brick scope; Ingot-4 pins them in `bricks.lock` and emits `brick-cite` rows | Haiku | M: 900 | B1a, K1a | By hash the module in Ingot-4's top equals the brick's module-as-top; `gate/ingot4/regfile-*` and `stack-*` ids unchanged as `brick-cite` rows; `check-evidence` unchanged; `check --deep` passes |
| **B2** | **`rom-image`, `read-reg`, the `rom-cut` contract and `rom-model`** | Sonnet | M: 700 | K3 | Image checked over every address at `addr_w=8`; module names differ per image; the cut contract and assumption id written once and referenced by ING04 and the Ingot-8 spec; vote shows the image in Verilog |
| **B3** | **`ram-flops`, the `sram-port` contract and `ram-model`** | Sonnet | L: 1,100 | B1b (`regfile`), B2 | `ram-flops` refines `ram-model` for each `rw_collision`, **monolithic**, with `regfile` under `contains`; the 1,024-bit cap enforced by a typed error; `block-ram` agrees with `ram-model`; twin exhaustive; measured cell counts in the README |
| **B4** | **`port-latch`, `input-sync`, `gpio`** | Haiku | M: 600 | K3 | Twin exhaustive; `intel4004-simulator` `WRR/RDR/WMP` vectors replay; the structural check of `input-sync` rejects a direct pin |
| **B5** | **`port-decoder`, `mmio-decoder`** | Sonnet | M: 700 | K3 | Three properties each a claim; exhaustive over all `2^addr_w`; overlapping and misaligned tables rejected by the builder; digest in module names |
| **B6** | **`timer`, `clock-enable-div`**. Depends on **B4** because the timer's control register *is* a `port-latch` (it lists it under `contains`) | Sonnet | M: 900 | B1b (`up-counter`), B4 | Twin exhaustive; invariant base and step; monolithic claim; set-beats-clear rule tested; five sabotages rejected; oracle agrees on random streams |
| **B7** | **`shift-register`** (including the 10-bit real instance, exhaustive) | Haiku | S: 400 | K3 | Real 10-bit instance exhaustive; direction and load-priority sabotage rejected |
| **B9** | **`reset-sync`** (and the two-valued assumption text) | **Sonnet** | S: 400 | K3, B4 | Structural check (assert reaches every flop, only release registered); assumption ids cited; asynchronous-release sabotage rejected |
| **B8** | **`edge-detect`, `uart-tx`, `uart-rx`** with the closed-form waveform oracle and the second receiver model | Sonnet | L: 1,500 | B6, B7 | Part 1 `step` claims; part 2 exhaustive over all 256 bytes at two bit times; part 3 pin simulation and loopback `tested`; no `bounded(N)` anywhere; the mid-tick start-edge sabotage rejected |
| **B10** | **`bcd-adjust`, `onehot-encode`, `pc-counter`** (promotion of `pc` regenerates `ingot4` receipts, reviewed) | Haiku (`pc-counter` Sonnet-reviewed) | M: 700 | K3 | Each exhaustive or SAT as 4.1; simulator DAA vectors replay; `check-cpu` green after the `pc` promotion |
| **B-cbus** | **`cbus4`** monitor and claim (signals from ING04 section 5.2) | Sonnet | M: 700 | K3, ING04 merged | Monitor accepts the simulator's replay and rejects both planted slaves |
| **B11** | **`rom-port-chip`, `ram-reg-chip`**, monolithic, `contains` recorded | Sonnet | L: 1,600 across 2 PRs | B2, B3, B4, B5, B-cbus | `intel4004-simulator` ROM, RAM and port replay through the `cbus4` monitor; select sabotage rejected; `cells` and state bits within limits (320 bits) |
| **B12** | **Ingot-8 kit set** (4.4) | Sonnet | XL: 3,500 across 3 PRs | K4, B1a, B3 | As ING01 3.7 |
| **B13** | **`debounce`, `pwm`, `spi-master`, `watchdog`** | Haiku | M: 1,000 | B6, B7 | Directed vectors; key-sequence and glitch sabotage rejected |
| **B15** | **`fifo`, `irq-controller`** (later) | Sonnet | M each | B1b, B3 | As 4.2 |

**B1a amendment (implemented).** Nine combinational bricks are registered in `brick-proofs`, instance form only, each with an independent model in `brick-models`, a contract, a receipt and lock rows written by `gen`, and `conform` validated including row 5c (every registered instance swept, no survivor, none equivalent only under `Env`/`Inv`, so no `constrained_equivalents` statement is made by any of them). Ingot-4's receipts and `bricks.lock` are untouched (checked with `ingot4-proofs check`, `check-cpu` and `check-evidence`). Where the built brick differs from the row above:

* **Parameter sets** (real / twin): `full-adder` `form=instance` (real, no twin: see 3); `ripple-adder` `width=4` and `width=8` real, `width=2` twin; `incrementer`, `decrementer`, `subtractor` `width=8` / `width=2`; `equal` and `is-zero` `width=8` / `width=5` (the twins are width 5 so that they take the chunked AND/NOR path of the builder the real instance takes, not a single gate); `mux-tree` `n=8;w=4` / `n=4;w=2`; `decoder` `bits=4` / `bits=2`. `ripple-adder` has **two real instances**, so "one real set" of the slice brief became "at least one": `width=8` (131,072 inputs) is enumerated in the receipt like `width=4`, and, since the sweep enumerates netlist against specification only (2.14), its mutants are enumerated too (within the 2^20 cap; so are those of the `equal` and `subtractor` `width=8` sets); it is the instance an Ingot-8 chip would cite.
* **Collapsed miters, found in review and fixed.** The first versions of the `incrementer` and `decoder` models were `a + cin` and "select equals the constant `i`", which the encoder folds into the netlist's own structure: both receipts said `collapsed constant-fold` (1 variable, 2 clauses), which VER18 6.6/7 does not count as independent evidence. The models are now `a - (0 - cin)` in `w + 1` bits (the form the worked `ripple-adder` model uses) and `sel < i + 1 and not sel < i` per output, and **every `/miter` row of every combinational brick says `collapsed no`**; `tests/test_comb_bricks.rs` asserts it for all of them. **One declared exception, for wiring only.** `input-sync` (B4) is `q = rst ? 0 : s2`, `(s1', s2') = rst ? (0, 0) : (pin_in, s1)`: multiplexers and wires, so every faithful model hashes to the netlist's own AIG nodes and its `miter` is constant false before any CNF. Reshaping the model to avoid that would obfuscate it and add no evidence. Instead every brick answers the required hook `BrickProof::collapsed_miter_reason(params)` (no default), `input-sync` states a reason, and conform row 6c (2.14) holds it to it (no combinational cell, exhaustive rows, a clean sweep, rejected wiring sabotages, and the contract's label; the sweep of a cell-less brick is flop and reset edits only and says nothing about wiring). Row 6b likewise counts a row as SAT evidence only if it says `collapsed no`. The receipt keeps `collapsed constant-fold` and the contract says the miter is `trivial-miter` and the `exhaustive` row is the functional evidence.
* **Independence is at source level plus the native enumeration.** The `BvDomain` `add`, `sub` and `ult` are themselves encoded with an add-invert or gate-level recipe, so for `full-adder` and `subtractor` the model and the netlist are not unrelated circuits at the CNF level; what is independent is that no model file names or restates the builder's chain, and that the native form (plain integers) is compared with the netlist on every input of the enumerable sets.
* **Row 6 amended for a brick with no size (divergence 3).** `full-adder` has no width, so the kit's twin has nothing to scale. A first version registered `full_adder_twin`, a renamed copy of the same five gates; its miter had the same CNF digest as the real one, which is a second claim about one circuit, not evidence about a generator. Row 6 now says (2.14 table): a brick whose required `no_size_parameter()` hook (no default, as for `time_dependent`) answers `true` registers exactly one set, role real, which must itself be enumerated with `domain full`. New reason `parameterless-shape`; the `conform` tests cover a size-less brick that passes, one with no exhaustive row, one with two sets, and a sized brick with no twin (still `no-twin`).
* **`mux-tree` registers powers of two only.** The builder's doc comment says a select `>= n` "clamps to the last input"; for `n = 6` the tree picks input 4 at select 6, so a claim over all selects would fail and a claim restricted to selects `< n` would be an `Env` (a constrained equivalent). The brick does not register other `n`. The builder comment is tracked as issue #22165 (`hnl-bricks-comb` is not edited here). The real instance (35 input bits) has the `miter` row only, as 2.14 item 4 allows; the twin is enumerated.
* **Measured sweeps** (debug build, one claim each; every mutant killed): `full-adder` 23 (its one real set, no twin), `ripple-adder` 92 (w4), 46 (w2), 184 (w8), `incrementer` 72 / 18, `decrementer` 96 / 24, `subtractor` 214 / 58, `equal` 47 / 30, `is-zero` 18 / 13, `mux-tree` 84 / 18, `decoder` 172 / 26 (real / twin); whole `conform` about 30 s debug.
* The planted-defect `Dummy` of K3's tests keeps the worked brick's first two sets so those tests still speak of one real instance and one twin.

### 7.3 Recommended waves (two PRs in CI at once)

| Wave | PR 1 | PR 2 | Why |
|---|---|---|---|
| 1 | K1b (hw-proof, report) | K2 (crate split) | Independent crates; K2's receipts-unchanged test guards everything after |
| 2 | K1a (`brick-kit`) | SUB (substitution engine) | SUB touches only `hw-proof`; it is off the critical path and validated on Ingot-4 before any use |
| 3 | K3 (template, `conform`) | | One slice: K5 may not share its wave (depends on K3) |
| 4 | B14 (`vga-timing`) | K4 (sweep harness) | GPU first, as the owner asked; K4 unblocks B1a |
| 5 | B1a (combinational retro-claims) | K5 (votes hook) | B1a needs K4 |
| 6 | B1b (first chip citations) | B2 (`rom-image`, ROM cut) | First citable evidence; the cut language defined |
| 7 | B3 (`ram-flops`) | B4 (`port-latch`, `gpio`) | The two shared memory and port bricks |
| 8 | B5 (`port-decoder`) | B6 (`timer`) | After this wave all three consumers can start chip-level work |
| 9 | B7 (`shift-register`) | B9 (`reset-sync`) | Small; unblock UART and the tapeout wrapper |
| 10 | B8 (UART) | B10 (4004 small bricks) | |
| 11 | B-cbus | B12a | Consumer-specific from here: either MCU first, only waves 11 on reorder |
| 12 | B11a | B12b | |
| 13 | B11b | B12c | |
| 14 | B13 | | |
| later | K6 (when #21537 merges; any free slot), B15 | | |

**Parallelism.** Within a wave the two PRs are independent *and* collision-free by
the layout of 3.2. B4, B5, B7, B10 and B14 depend only on K3 and can be written at
any time. The shared critical path to "all consumers unblocked" is B1b, B2, B3,
B4, B5, B6 (waves 6 to 8). Haiku slices (K2, K5, B1a, B1b, B4, B7, B10, B13) can
be drafted by separate sessions; only CI is serialised.

**Definition of done for kit v1.** The catalogue of section 4 up to B10 is
`validated` per 2.14; **Ingot-4 cites `regfile` and `stack` through
`bricks.lock`** with receipts and evidence ids unchanged; `SUB` has run on
Ingot-4 and agrees with the monolithic verdict (a `SUB` acceptance, not a brick
slice).

---

## 8. Owner questions

Closed by the owner's earlier decision: the order of the two microcontrollers
(either; Ingot-8 will also be built).

**Settled with defaults** (proceed on these unless the owner objects). Owner:
defaults accepted (2026-12-15), items 1, 2, 3, 5, 6 and 7 below:

1. **Brick id family.** `gate/brick/<name>/<slug>/<obligation>` with chip token
   `brick`. Note: this is an **ING00 section 6.1 amendment**, made in K1b (no
   `evidence-kinds.json` row was needed, see 2.2).
2. **Crate layout.** `hnl-builder` keeps only `NetlistBuilder`; families
   `hnl-bricks-comb`, `-mem`, `-io`, `-bus`; `brick-kit`, `brick-models`,
   one `brick-proofs` program and library (section 3).
3. **MCS-4-style chips are functional, not pin-level**, and their slave interface
   is `cbus4` (ING04 section 5.2); phase logic is a Level 2 adapter owned by ING06.
   (This also closes the earlier "who owns the phase encoding" coordination
   question.)
5. **Warrant contracts** are required for `validated` once VER04w slice 4
   merges (K6); `contract: pending` until then.
6. **Enumeration budget.** Keep the `ingot4-proofs` setting of 24 bits. The engine
   ceiling is 30 bits and the binding limit is `MAX_ENUM_WORK = 2^30` (2.9).
7. **Cross-spec ownership** is as in section 10: ING05 owns the format, the kit and
   the brick slices; ING04 owns the ISA, the oracle ledger, `cbus4` semantics and
   the chip; GPU00 owns G1 and the VGA numbers.

**Formerly open for the owner.** Owner: default accepted (2026-12-15) for both
items below:

4. **On-die RAM cap.** Default: **1,024 bits** (the engine's `MAX_STATE_BITS`),
   so `ram-reg-chip` (320 bits) fits and Ingot-8M's 256 bytes (2,048 bits) needs
   either a macro behind the `sram-port` contract or an engine change raising the
   limit. Decide after B3 measures real cell counts. (Owner: default accepted,
   2026-12-15; the B3 measurement decision still stands.)
8. **Retiring Ingot-4's chip-scoped evidence ids.** Default: **keep them**; they
   continue as `brick-cite` rows. Retiring `gate/ingot4/regfile-16x4/*` and the
   stack ids in favour of `gate/brick/...` would change `hw-claims.json`, the
   report and `ingot4-ids.proposed.json`, and is a separate change the owner
   approves. (Owner: default accepted, 2026-12-15.)

---

## 9. Differences from ING01 (proposals, need owner acceptance)

* ING01 4.1 leaves splitting `datapath` out of `hnl-builder` to the first brick PR;
  this document decides it (section 3): whole files, `datapath` deleted, a
  hash-identical slice (K2). The combinational family is `hnl-bricks-comb` (not
  `-arith`).
* ING01 4.1's brick claim key gains `version`, canonical `params`, a defined claim
  content (`brick-claim`, `claim-sha`) and a citation mechanism (`bricks.lock`,
  `brick-cite`), with the rule that only instance-form bricks are citable.
* ING01 4.2 places `sram-port` at "2M"; it moves earlier, as a *contract* with no
  rung plus the `ram-flops` brick, because Ingot-8's whole-chip proof and
  Ingot-4X's memory chips need it.
* ING01 5 treats Ingot-8M as the first MCU; this document plans Ingot-4M, Ingot-8M
  and Ingot-8 as consumers of the same shared bricks, per the owner's decision.
* ING01 5.1's "256 B" on-die SRAM is reconciled with the engine's 1,024-state-bit
  limit (4.1).
* ING01 4.3's multiplier and "bounded(N)" wording: time-dependent bricks use the
  GPU00 7.5 pattern and are never labelled `bounded(N)` for waveforms (2.10).
* `mask-unit` is dropped from ING01's peripheral list for v1 (chip-local in GPU00).

## 10. Cross-spec name and ownership table

**Ownership.** ING05 (this document) owns **the receipt format, the kit crates and
every brick slice**. ING04 owns **the ISA, the oracle ledger, `cbus4` semantics and
the chip**. GPU00 owns **G1 and the VGA numbers**. ING06 (future) owns **the Level 2
adapter** from a chip's bus to `cbus4`. Names below are the reconciled ones; an
old name in another document is a pointer to the row.

| Name | Replaces / earlier names | Contract text owner | Brick, claim and slice owner | Notes |
|---|---|---|---|---|
| `rom-cut` (contract) | ROM port wording in PF46 option B | ING05 | ING05 | Contract, model, assumption id; no rung. Only the `sync1` register is a brick |
| `rom-image` | `rom-table` | ING05 | ING05 | Image digest in key and module name; exhaustive over addresses |
| `sram-port` + `ram-model` | | ING05 | ING05 | Contract and model; no rung; macro outside our gates |
| `ram-flops` | | ING05 | ING05 | At most 1,024 state bits by default |
| `port-latch` | | ING05 | ING05 | Also the timer's control register |
| `shift-register` | `shift4003`, `mcs4-shift` | ING05 | ING05 | The 10-bit instance is `width=10`; no chip name |
| `bcd-adjust` | `bcd-adjust4` | ING04 (DAA semantics) | ING05 | `w=4` is a parameter |
| `onehot-encode` | `kbp4` | ING04 (KBP mapping, chip-local) | ING05 | Small encoder in `hnl-bricks-comb` |
| `cbus4` | `mcs4-bus-adapter`, phase strobes | **ING04 section 5.2** (signals) | **ING05** (brick, monitor, claim, slice) | Single clock, combinational `rdata` |
| `rom-port-chip` | `rom4001`, `mcs4-rom-port` | ING04 | ING05 | Behind `cbus4` |
| `ram-reg-chip` | `ram4002`, `mcs4-ram-port` | ING04 | ING05 | `chip_select` `Any` or `Id(n)` |
| `nibble-bus-adapter` | `mcs4-bus-adapter` | **ING06** | ING06 | Level 2: all phase logic |
| `vga-timing` | | **GPU00 section 7.5** (contract text) | **ING05** (brick, claims, slice) | Generic; interface in 4.5 |
| G1 glue and `ig1_mask` | `mask-unit` | GPU00 | GPU00 | Chip-local until a second consumer; strobes, `f`/hold, the 16-clock offset, the mask |
| lane ALU, 4004 ALU, decoders, `acc_cy` | | chip specs | chip crates | Chip-local; keep chip-scoped claims |
| `regfile`, `stack`, adders, mux, counters | existing names | ING05 | ING05 | `regfile`/`stack` cited by Ingot-4; adders and the rest are claimed but used inline by Ingot-4 |
| `brick-models` | ING04 section 5.5's model crate | ING05 | ING05 | One file per brick; independent of the builders |

## 11. Non-goals

* No implementation: this document adds no code.
* No parametric ("for all W") brick claim; claims are per instance (2.6, 5.3).
* No pin-level or electrical modelling of the MCS-4 chips.
* No SRAM macro contract beyond the port; the macro is outside our gates.
* No claim of composition from bricks until `SUB` has run and agreed.
* No edit to ING00 section 2.1, PF46 section 4.3, ING04 or GPU00.
* No claim of `proved`; the ceiling is `checked` (and `exhaustive`) with the
  `tcb.*` assumptions of VER18 section 9 still open.

# PROPOSED: hardware ids for the Ingot-4 claim rows (VER18 section 9.2, #20808)

**Status: proposed, REQUIRES OWNER SIGNATURE. Nothing in this directory's signed or pinned
files has changed.** `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and
`non-claims.json` are byte-identical to `main`, so no report's catalogue pin (AC-14) changes and
the Python release gate behaves as before.

## What this is

The 48 hardware claim rows of `code/programs/rust/ingot4-proofs/evidence/hw-claims.json` rest on
assumptions that VER18 section 9.2 names and the catalogue does not yet contain. This proposal
lists them, with the bucket each would take, in the unsigned file
[`ingot4-ids.proposed.json`](ingot4-ids.proposed.json) (schema `ver13-proposed-ids-v1`; its
`decided_by` reads `PROPOSED - requires owner signature`).

| Id | Layer | Kind / status | Proposed bucket |
|---|---|---|---|
| `gate.clocking.bounded-cycles-per-instruction` | gate | model / assumed | a |
| `gate.reset.single-clock` | gate | declared / floor | a (floor) |
| `gate.isa-model.rust-not-warrant` | mc | model / assumed | c |
| `gate.isa-model.matches-oracles` | mc | model / assumed | c |
| `gate.rom.latency-zero` | gate | declared / floor | a (floor) |
| `gate.reset.async-controls-state-independent` | gate | model / assumed | a |
| `gate.single-clock-domain` | gate | model / assumed | a |
| `tcb.hnl.from-netlist-correct` | gate | trust / assumed | c (partial evidence: tested, #22227) |
| `tcb.hw-proof.control-faithful` | gate | trust / assumed | c |

All nine are used: the sequential, reset, `from_netlist` and control ids by every SAT or sequential row,
the ISA, memory, ROM and clocking ids by the `cpu-w8/refine` and `cpu-w12/refine` rows.

## How the report treats them

`ca-assurance-report --check-hw-claims` accepts an assumption id of a hardware row only if it is in
`catalogue-v1.json` or in this proposal, and in the second case reports it as **open and unsigned**
(`unsigned N` per row, the list of ids in the footer). A proposal entry can only be `assumed` or `floor`,
never `discharged`, and an id the catalogue already signed must be removed from the proposal. The Python
release gate does not read this file, and a report that listed one of these ids would still be refused by
it ("has no bucket") until the owner signs them. That is deliberate.

## What the owner signs

1. Move the nine entries into `catalogue-v1.json` (regenerate with `generate_assumption_catalogue.py`,
   which needs the VER13 spec tables extended to match) and into `buckets-v1.json` with the bucket
   above; regenerate every `assurance_report.json` (catalogue pin, AC-14).
2. Decide the two new `tcb.*` ids. `release_gate.py` adds five tool-trust ids to every certificate-backed
   claim itself (`ALWAYS_ASSUMED`); `tcb.hnl.from-netlist-correct` and `tcb.hw-proof.control-faithful` are
   proposed in bucket (c) like them, and become part of the always-assumed set only if the gate is changed.
3. Decide the bucket of the gate-layer ids. The proposal follows the existing convention (gate layer is the
   platform baseline, bucket a) except where the claim is about our own model or tools (bucket c).
4. For the gate to rank these rows, amend VER31 with a `checked` generator label (VER18 HQ2): the manifest
   writes `checked`, which `release_gate.py` does not accept today.

Per-chip ids (for example one id per Ingot-4 block) were considered and not proposed: every assumption
here is about the engine or the model, not about one block, and the claim id already names the block.

## Addendum: three cut and clock-domain ids (ING05, slice K1b)

`ingot4-ids.proposed.json` also lists `cut.rom.function-of-address`, `cut.sram.contract` and
`gate.cdc.async-input-synchronised` (ING05 sections 4.1 and 6), proposed in the same way: assumed or
floor, bucket a, never discharged. The first two are about a memory that is outside our gates, so
they have no discharge plan; the third is discharged per netlist by a structural lint. The family
`cut` is not in VER13's family list, so signing the first two needs the owner to add it or rename them.

## Addendum: the recovery and removal id (ING05, slice B9)

`ingot4-ids.proposed.json` also lists `gate.reset.recovery-removal-met`, proposed in the same way:
floor, bucket a, never discharged.  The two-valued gate semantics has no time, so no claim of the
`reset-sync` brick (ING05 section 4.2) covers the recovery and removal times of its reset pins or of
the pins `rst_out` drives in a wrapper.  No timing analysis is run, so it has no discharge plan.

## Addendum: the physical-boundary ids, as of A5 (#22228)

Nothing in the signed files changed, and no proposal entry is `discharged` (a proposal cannot say so). What
changed is the text of three entries in `ingot4-ids.proposed.json`, the evidence behind two of them, and one new
entry (`tcb.hw-proof.boundary-check-correct`):

| Id | Rung of the evidence | Evidence | What stays assumed |
|---|---|---|---|
| `gate.single-clock-domain` | structural-checked (own uncertified checker, no certificate; trust `tcb.hw-proof.boundary-check-correct`), per netlist | `ingot4-proofs/receipts/boundary.txt` (15 netlists, regenerated byte for byte by `check-boundary`) | the silicon has one clock tree good enough for ideal flip-flops (`gate.sequential.ideal-dff`) |
| `gate.reset.async-controls-state-independent` | structural-checked (same), per netlist; each pin is `rst`, a constant or a BUF/NOT chain to one of them | the same receipt | the board holds `rst` a whole clock and releases it synchronously (`gate.reset.single-clock`); the wrapper's reset synchroniser is tested only |
| `gate.rom.latency-zero` | none | the board protocol, written into the entry (no discharge plan: it is a floor) | everything: it is documented, not enforced, and it also assumes the hand-written wrapper (not in this repository) passes `rom_addr`/`rom_data` through unregistered |
| `tcb.hw-proof.boundary-check-correct` | (new, `trust` / `assumed`, bucket c) | the residual trust of the two structural rows above | that `hw_proof::boundary` decides correctly; discharged by an independent second implementation or a Yosys/ABC vote |

The hardware rows of `hw-claims.json` still list all three ids among their assumptions, because the reader's
minimum-assumption rule requires them on every sequential and refinement row. The boundary receipt is a separate
file that binds to the same netlists by their `hnlf-sha256` digest, and `check-boundary` requires the set of
netlists it checks to equal the set the proof receipts cite.

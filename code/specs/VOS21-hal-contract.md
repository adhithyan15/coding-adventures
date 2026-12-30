# VOS21 -- The HAL Contract: Effects as Data

**Status:** Specified by this document (backlog VOS-025a). No HAL
implementation exists: no `vos-hal-*` crate, no allowlist enforcement, no
`class image` profile may execute commands through it yet. This document
settles the allowlist format and the claim names VOS04 section 9 item 9
defers here.

**Layer:** Kernel model and evidence profile. It makes concrete the third
leg of [VOS04](VOS04-component-catalogue.md) rule 6 (effects as data): the
closed command vocabulary (leg 1, checked on contract packages) is stated
here as the contract the HAL's allowlist (leg 2) validates, and the
image-agreement obligation (leg 3) is the consumer-side contract a `prot`
implementation will carry.

**Parent:** [VOS00](VOS00-verified-os-program.md) (the verified OS program),
[VOS02](VOS02-interface-contracts-and-profile-linking.md) (profiles name
boards by the EMU00 map; the `image` build's two named builds).

**Builds on:** [VOS04](VOS04-component-catalogue.md) (rule 6: closed
vocabulary, HAL allowlist, image agreement; rule 7: time is an input;
decision 1.2's provisional claim names), [EMU00](EMU00-emulator-framework.md)
(the board map of section 5.2, the `rv32-virt-lite` device list and the
`mem`/`irq` wiring language), [VOS20](VOS20-thread-lifecycle-profile.md)
(the K0 spine entries, whose device effects become HAL commands in Boot-1).

---

## 0. How to read this document

Rule 6 says a leaf has an empty capability footprint and the HAL is the
only crate that executes commands. This document specifies the **contract**
that makes that sentence checkable: what a command is (section 1), which
crate owns which half of the machine (section 2), the static allowlist the
HAL validates every command against (section 3), the evidence the HAL owes
(section 4), and the direction of the teaching-rung dependency (section 5).
Section 6 turns the review's control list into normative gates; section 7
says what stays out.

## 1. A command is data, never a capability

Every interface that returns commands declares them as a **closed enum in
its contract package**:

- no variant carries a raw address, a CSR number, or an MMIO offset;
  payloads are opaque ids, bounded indices, and data bytes;
- a leaf therefore cannot even **construct** a request for an arbitrary
  location: the ill-formed command is unstatable, not merely rejected;
- closedness is checked on the contract package, where the enums live
  (SH19; the negative control — a contract enum that carries a raw address
  is rejected — is VOS-D077, done in VOS-039b-2a).

The HAL executes commands; nothing else does. A crate that needs an effect
returns data and the HAL turns it into action after validation (section 3).
`prot`'s configuration image is an effect too: its safety tier carries the
image-agreement obligation (`load(d)`'s image grants exactly what
`check(d, ..)` allows, no more and no less), so the model cannot be proved
safe while the registers the HAL writes grant something else.

## 2. The ISA crate and the board crate split

The machine is described twice, by two owners:

- the **ISA crate** owns the instruction set: encoding, decoding, and the
  semantics of each instruction as a sequence of commands. It knows
  registers and CSRs; it knows no addresses, no devices, and no board.
- the **board crate** owns the EMU00 board map: devices, `mem` ranges, `irq`
  wiring, image slots. It knows addresses and devices; it knows no
  instruction semantics.

The HAL sits between the leaves and the hardware and is the only crate
that executes. It takes commands (section 1) plus the board map plus the
owning domain, and emits device actions. Neither the ISA crate nor the
board crate executes anything; neither depends on the other. A new board is
a new board crate and a regenerated allowlist, never a HAL change; a new ISA
is a new ISA crate, never a board change.

## 3. The command allowlist

The HAL validates every command against a **static allowlist** built from
the board map and the owning domain, before executing it. The allowlist is
generated, not written: its inputs are the board crate's map and the
profile's domain assignment, and its output is a table with one row per
(command, device, domain) triple the profile admits:

| Field | Meaning |
|---|---|
| `command` | the closed-enum variant (section 1), named, never an opcode number |
| `device` | the board-map device the command may touch (a `map` row, not an address) |
| `domain` | the owning partition tag allowed to issue it |
| `bounds` | the payload bounds: index ranges, byte counts, FIFO depths |

A command outside the allowlist is **rejected, never executed, and
recorded**: the rejection and the offending command enter the HAL's
evidence log. The allowlist is fixed at image-build time (VOS22): nothing
at runtime extends it, and a runtime that executed what the table does not
list fails the image-agreement obligation by construction.

For the `rv32-virt-lite` board (EMU00 section 5.2) the first allowlist
covers the UART console (bounded indices, FIFO depths of 16), the timer
compare (the owning domain only), and RAM/ROM through their `slot` names —
never raw `0x10000000`-style addresses, which no command can even name.

## 4. The claims the HAL owes

Decision 1.2's provisional names (`budget`, `partition-time`,
`partition-health`, `isolation`) are consumer-side scheduler claims; their
exact form is settled in each contract's PR-C, not here. The HAL's own
evidence claims are:

- **allowlist-complete**: every command the image's leaves can construct
  has a row (a constructible command with no row is a contract bug, found
  before any execution);
- **reject-recorded**: every rejected command is logged with its variant,
  device, domain, and reason; the log is part of the evidence;
- **negative control**: an out-of-range command — a variant for a device
  not in the board map, a domain that does not own the device, an index
  past the bounds — is rejected (section 6, control H3).

## 5. The CP/M rung consumes this contract

The CP/M teaching rung (a guest OS issuing console and disk commands)
consumes this contract: its BDOS-style calls are HAL commands (section 1),
validated against the rung board's allowlist (section 3). The dependency
runs one way — the rung depends on the contract, never the reverse: no
rung-specific variant enters the closed enums, and no rung behavior widens
the allowlist format. A rung that needs an effect the contract cannot state
is a contract gap to file, not a local extension to make.

## 6. Negative controls (normative)

Each row is a gate obligation on the first HAL implementation (VOS-025b and
later): the setup **must** fail for the reason stated.

| # | Setup | Must |
|---|---|---|
| H1 | a contract enum variant carrying a raw address, CSR number, or MMIO offset | rejected at contract check (VOS-D077, done) |
| H2 | a command naming a device not in the board map | rejected, never executed, recorded |
| H3 | an out-of-range command: wrong domain, index past bounds, FIFO depth exceeded | rejected, never executed, recorded |
| H4 | a constructible command with no allowlist row | contract bug: image build refuses (allowlist-complete) |
| H5 | a runtime that executed a command the allowlist does not list | fails image-agreement; the image is not gated |
| H6 | a rung-specific variant smuggled into the command enums | rejected at contract check (closed vocabulary) |

## 7. What this document does not do

- It implements nothing: no `vos-hal-*` crate, no ISA/board crate split in
  code, no enforcement. Those are VOS-025b and later.
- It states no scheduler claims: `budget`, `partition-time`,
  `partition-health`, and `isolation` keep their provisional names until
  each contract's PR-C settles them.
- It states no timing rule beyond pointing at rule 7: time arrives as an
  input with an overflow rule, never as a read.
- It selects no shipped board or domain assignment: `rv32-virt-lite`
  above is the worked example the first allowlist is generated from, not a
  product decision.


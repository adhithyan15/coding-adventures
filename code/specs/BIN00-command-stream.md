# BIN00 — command-stream: table-driven binary parsing

| Field | Value |
|---|---|
| Crate | `command-stream` |
| Uses | nothing; `no_std + alloc`, `#![forbid(unsafe_code)]`, capabilities `[]` |
| Schemas built on it | `brother-ql-lang` ([PRN26](PRN26-printer-language-parsers.md)), `usb-wire` ([USB00](USB00-usb-host-core.md), [USB03](USB03-usb-host-fake-and-printer-class.md)) |
| Status | Build |

## Why

Printer command languages, USB descriptors, status replies and later file and
radio formats are all the same job: read untrusted bytes against a layout that
is known in advance. One engine, driven by `const` data, is written, reviewed
and fuzzed once. A schema is data, never code, and is never generated at run
time.

## The schema model

| Layer | Type | Describes |
|---|---|---|
| record | `Record`, `Field`, `Kind`, `Check`, `Rule` | a fixed or length-dependent layout: 1 to 8 byte integers in either byte order, named bit fields, open or closed enums, reserved-must-be-zero, byte runs (fixed, counted by an earlier field, or the rest), count-prefixed arrays, cross-field equalities |
| command stream | `Table`, `Command`, `Payload` | prefix-dispatched streams: longest prefix wins; payload from a field, a product of two fields, a terminator, or a run of one byte |
| order | `Order`, `Transition`, `Action` | which command may follow which, with counters (declared line count equals lines present) |
| record tree | `TlvSchema`, `TagSpec`, `TreeRule` | TLV and length-prefixed records nested by a parent table or by containers: total-length, child-count and uniqueness rules |

Array items are flat: an array inside an array item is rejected. The engine has
no recursive function.

## Guarantees

1. **Total.** Any input gives a value or a typed error. Non-test code denies
   `clippy::indexing_slicing`, `arithmetic_side_effects`, `unwrap_used`,
   `expect_used`, `panic` and `as_conversions`.
2. **Bounded.** `Limits { max_command_bytes, max_payload_bytes, max_nodes,
   max_total_bytes }` for streams; `max_nodes` and `max_depth` for trees;
   `max_items` for arrays. A declared length above its bound fails when the
   header is read. Nothing is allocated from a declared length or count. A
   stream parser holds at most one incomplete command. Listings have a byte cap.
3. **Typed errors** carry a byte offset, identifiers and numbers, never input
   bytes. A failed stream parser stays failed until `reset`.
4. **Round trip.** `encode(parse(b)) == b` for every input a strict parser
   accepts, and `parse(encode(v)) == v`.
5. **Chunking.** Any split of a stream gives the same events and errors.

## Modes

| | Strict | Lenient |
|---|---|---|
| unknown bytes | error | one `Opaque` event per run, then resynchronise |
| bad field value | error | noted on the node |
| truncated or oversized | error | treated as opaque bytes |

After an opaque run the next three commands are marked `low_confidence`. Both
modes are one code path, so input that strict mode accepts gives the same nodes
in lenient mode. Order rules are applied by the caller, not by the parser.

Strict mode therefore covers syntax and field values only. A decoder must run
`Machine::step` on every command and require `is_complete`, enforce the
format's preamble, and act on nothing before `finish` succeeds. Lenient output
must never authorise sending.

A terminated payload is at most the least of its own `max`,
`max_payload_bytes`, and what `max_command_bytes` leaves after the header and
the terminator; the encoder applies the same bound. An array item's `Rule`s are
checked for every item and reported at the array's field.

## Faulting validator (feature `testing`)

`testing::FaultingValidator<V, F>` wraps a `JobValidator` with a fault source
`F: FnMut(ValidatorOp) -> Option<ValidatorEffect>`. The crate takes no
dependency on DIO00 `fault-plan`: a plan plugs in as a closure over its `next`.

| Op | When consulted |
|---|---|
| `ForJob` | `FaultingValidator::for_job` |
| `Push`, `Finish` | each call, unless already failed |

| Effect | Meaning |
|---|---|
| `Reject(rule)` | this call fails with `rule` |
| `RejectAfter { bytes }` | the push that would pass `bytes` fails whole, rule `FAULT`; the inner validator never sees it |
| `AcceptEverything` | yes to everything until `reset`, inner validator not asked |

Any failure, injected or inner, latches until `reset`. `reset` clears the
effects in force and keeps the fault source's place.

## USB schema (`usb-wire`)

SETUP packet; device, device qualifier, configuration and other-speed trees
(interface, endpoint, interface association, unknown class-specific records
skipped and preserved); string descriptors; BOS; printer-class GET_DEVICE_ID
with its 2-byte big-endian length, which counts itself, and `KEY:VALUE;` text.
The string and device-id layouts are private: their raw values can hold a
serial number, so only redacting types leave the crate (USB00 invariant 10).
A strict configuration schema checks `bNumInterfaces` and `bNumEndpoints`; a
tolerant one does not, for devices that miscount. BOS is not mentioned by the
USB specifications here; it follows USB 3.2 §9.6.2 and is unverified.

## Tests

Properties with mutants that must fail, exhaustive small domains, fuzz targets
with budgets, hostile inputs, chunk-split equivalence, fault matrices, and a
weakness matrix per crate ([VER15](VER15-weakness-registry.md),
[VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md)). Nothing is proved;
every row says what was tested.

## Deferred

- `FaultingValidator` over DIO00 `fault-plan` (PRN26): `fault-plan` is on a
  separate branch; the fault matrices here inject through test-local wrappers.
- Text runs for ESC/POS (`esc-pos-lang`).
- Migration of other formats: a separate change each.

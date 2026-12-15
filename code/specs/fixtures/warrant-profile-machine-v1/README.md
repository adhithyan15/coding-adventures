# warrant-profile-machine-v1

Positive and negative cases for the Warrant **`profile machine`** header
(`warrant NAME v1 profile machine`), its two declarations `machine` and `refines`,
and their lane gate, as specified in
[VER04y](../../VER04y-warrant-machine-refines.md) and implemented by slice 2 of
GitHub issue #20811 (grammar, parser and the lane gate; no checker semantics).
One file per case; the expected outcome is the first line: `-- expect: ok` or
`-- expect: W0xxx`. An optional `-- span: <text>` line pins where the diagnostic
points (the source text covered by the byte span must be exactly `<text>`).

The outcome is the result of the **explicit hardware parse entry**
(`parse_hardware_document`), which reads `file.profile` and accepts `hardware`
and `machine` alike. The runner (`warrant-grammar/tests/profile_machine.rs`) also
asserts the gate on every accepted `profile machine` document: the ordinary
`parse_document` refuses it with W0809.

Slice 2 stops at the parser: a document that holds a `machine` or `refines` is
parsed, and the checker refuses it (fail closed, W0815 / W0816) until slice 3
implements the rules of VER04y 4.3 and 5.4. Cases that need the checker are
therefore not in this directory yet.

| Files | Expect | What they pin |
|---|---|---|
| `pos-machine-*`, `pos-refines-*` | `ok` | every production of VER04y 4.1 and 5.1, including the worked examples of 4.4 and 6.4 |
| `pos-model-named-machine-*` | `ok` | `machine` and `refines` are contextual: ordinary names outside `profile machine` |
| `pos-hardware-constructs-in-machine` | `ok` | `profile machine` admits everything `profile hardware` does |
| `neg-w0814-*` | `W0814` | `machine` / `refines` outside `profile machine`; the two words used as names inside it |
| `neg-w0815-*` | `W0815` | a `machine` block the grammar cannot read |
| `neg-w0816-*` | `W0816` | a `refines` block the grammar cannot read, including the reserved `impl netlist` and one-row-per-line |
| `neg-w0801-*` | `W0801` | a bad `profile` clause, including `profile machine` on a v0 document |
| `neg-w0810-*`, `neg-w0811-*` | `W0810` / `W0811` | the hardware rules still apply inside `profile machine` |
| `neg-w0001-*` | `W0001` | a row word is not a declaration head |

The accepted side of the reservation is pinned too: `pos-example-named-machine`,
`pos-claim-named-refines`, `pos-module-named-machine` and
`pos-record-fields-named-machine-and-refines` show that only a model, binding,
constructor, record or type may not be called `machine` or `refines`. The two worked
examples (`pos-machine-accumulator`, `pos-refines-two-clock`) are the spec's own blocks
byte for byte; `tests/profile_machine.rs` extracts them from VER04y and compares.

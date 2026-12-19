# warrant-profile-hardware-v1

Positive and negative cases for the Warrant **hardware profile** header
(`warrant NAME v1 profile hardware`) and its lane gate, as specified in
[VER04w](../../VER04w-warrant-bits.md) and implemented in slices 2 to 4 of GitHub
issue #20810. One file per case; the expected outcome is the first line:
`-- expect: ok` or `-- expect: W0xxx`. Two optional header lines follow:
`-- span: <text>` pins where the diagnostic points (the source text covered by its
byte span must be exactly `<text>`), and `-- message: <text>` pins the diagnostic's
text (it must be exactly `<CODE>: <text>`; slice 3 uses it for the refusals of
VER04w section 6).

The outcome is the result of the **hardware entry points**
(`parse_hardware_document`, then `check_hardware`) for a document whose header
says `profile hardware`, and of the ordinary entry points (`parse_document`,
then `check_warrant`) for every other document. The runner also asserts the
gate itself on every hardware document: the ordinary entry points refuse it with
`W0809`, whatever else is wrong with the text.

| Files | Expect | What they pin |
|---|---|---|
| `pos-*.warrant` | `ok` | accepted forms, including names that only look reserved |
| `lane-refusal.warrant` | `ok` | the one document every lane test uses (VER04w 11) |
| `pos-op-*`, `pos-literal-bits`, `pos-nibble-alu`, ... | `ok` | slice 3: one accepted document per row of VER04w 3.5, and the example of 3.1 |
| `pos-worked-values.warrant` | `ok` | slice 4: every worked value of VER04w 5.1 as an `example`; the evaluator runs it (`tests/bits_eval.rs`) and every example must be true |
| `neg-w0301-*.warrant` | `W0301` | slice 3: width mismatch, mixed types, a range relation, a literal out of range, and (`s6-*`) every operator section 6 refuses, with its message |
| `neg-w0808-*.warrant` | `W0808` | `Bits<` in a document without `profile hardware`; the gate runs before the width check |
| `neg-w0811-*.warrant` | `W0811` | a written width or static argument that is not an integer in its range, or is missing; a shift count or bit index that is not a literal |
| `neg-w0001-*.warrant` | `W0001` | a malformed generic: the existing parse error, as for `Bytes<..>` |
| `neg-w0810-*.warrant` | `W0810` | declarations, clauses and types the profile does not admit; reserved names |
| `pos-bits-type-width-leading-zeros.warrant` | `ok` | `Bits<004>` is the width 4, as `Bytes<004>` is 4 |
| `reserved-name-*.warrant` | `W0810` / `ok` | the five reserved names (VER04w 3.6), and the same text without the profile |

This directory lives apart from the top level of `code/specs/` on purpose:
two tests read every top-level `*.warrant` and must never see a hardware
document (VER04w 11).

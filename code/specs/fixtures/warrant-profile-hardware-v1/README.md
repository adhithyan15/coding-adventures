# warrant-profile-hardware-v1

Positive and negative cases for the Warrant **hardware profile** header
(`warrant NAME v1 profile hardware`) and its lane gate, as specified in
[VER04w](../../VER04w-warrant-bits.md) and implemented in slice 2 of GitHub
issue #20810. One file per case; the expected outcome is the first line:
`-- expect: ok` or `-- expect: W0xxx`. An optional second line `-- span: <text>` pins
where the diagnostic points: the source text covered by its byte span must be exactly
`<text>` (slice 2 pins one for every refusal that has a non-empty span).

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
| `neg-w0202-*.warrant` | `W0202` | the checker's slice-2 stub: `Bits` parses, and is not yet checked |
| `neg-w0808-*.warrant` | `W0808` | `Bits<` in a document without `profile hardware`; the gate runs before the width check |
| `neg-w0811-*.warrant` | `W0811` | a written width that is not an integer in `1..=16`, or is missing |
| `neg-w0001-*.warrant` | `W0001` | a malformed generic: the existing parse error, as for `Bytes<..>` |
| `neg-w0810-*.warrant` | `W0810` | declarations, clauses and types the profile does not admit; reserved names |
| `neg-w0202-width-leading-zeros.warrant` | `W0202` | `Bits<004>` is the width 4, as `Bytes<004>` is 4 |
| `reserved-name-*.warrant` | `W0810` / `ok` | the five reserved names (VER04w 3.6), and the same text without the profile |

This directory lives apart from the top level of `code/specs/` on purpose:
two tests read every top-level `*.warrant` and must never see a hardware
document (VER04w 11).

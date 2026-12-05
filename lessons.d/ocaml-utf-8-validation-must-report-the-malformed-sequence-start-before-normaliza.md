---
category: Security boundaries
---

# OCaml UTF-8 validation must report the malformed sequence start before normalization

When the historical-web parser accepted arbitrary OCaml strings as HTML, a
handwritten UTF-8 classifier duplicated lead-byte, continuation, overlong,
surrogate, and maximum-scalar rules already maintained by the runtime. That
made validation easier to get out of sync and obscured the required byte-offset
contract.

Use `String.get_utf_8_uchar` at a byte cursor. If
`Uchar.utf_decode_is_valid` is false, report the current cursor: it is the
start of the malformed sequence. Advance by `Uchar.utf_decode_length` only for
a valid decoded scalar. Validate the original string before CRLF normalization
so the reported offset always refers to caller-supplied bytes. Keep regressions
for an incomplete `E2 82` prefix, encoded surrogate `ED A0 80`, overlong `C0
AF`, an invalid sequence following CRLF, a supplementary scalar, and U+10FFFF.

Scanner hot paths can reduce transient allocation by checking entity and raw
tag prefixes in place and comparing bounds by subtraction before indexing.
Avoid repeated substring construction in loops, and describe such allocation
improvements qualitatively unless allocation counts were measured.

# D202b: Carry typed origin through ordinary exhaustive controls

Ordinary unmonitored exhaustive subject controls now carry the actual result of
one admitted evaluation to their private negative-control decision. Only an
actual `V::Bool(false)` is a semantic detection; an empty-domain member remains
inconclusive and cannot claim the later member's witness. The generated public
`exh_*` result and stats keep their existing shape, and property/fuzz calls use
the same single evaluator through a positive projection. Packages with any
WX-F driver binding and all other monitor/suite profiles remain on the legacy
path pending the rest of D202b.

The D202a real-writer regression checks the healthy exhaustive rows separately
from a faulted direct member call, and verifies that `zero_echo` has
`verdict=fail`, `cases=0`, `discarded=2` without a failure-id field, while the
healthy `echo_is_identity` row passes with two cases. Under the selected
`echo/bool-field-flip` control the later actual refutation is the caught member;
the `never` control remains uncaught. No manifest schema fields were added.

Focused D202a writer/generator tests and the unchanged D171 role/driver
regeneration check pass. Property/fuzz, monitor, table, driver, and remaining
suite profiles remain open. The stale external harnesses still require one
coordinated regeneration after the shared-generator freeze; no adopter evidence
was replayed.

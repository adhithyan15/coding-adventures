# Warrant evidence rows follow the `spec` line (#22593)

The per-crate evidence rows watched only `code/specs/<crate>.warrant`, so a crate
that bound its contract document `code/specs/contracts/<c>/<c>.warrant` would
have had a row watching a file that does not exist.

## Changed

- Selection (`repositoryInputConsumersForCheckout`) and the Kiln export narrow
  each `warrantEvidenceRow` to the file on the `spec` line of the crate's
  `evidence.bindings`, read through an injected `repositoryReader`.
- A `spec` line that is neither of the two legal shapes, a missing or repeated
  `spec` line, or an unreadable bindings file fails selection.

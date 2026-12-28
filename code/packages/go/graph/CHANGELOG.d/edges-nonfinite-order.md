# Deterministic non-finite edge ordering

`Graph.Edges()` now orders all stored binary64 weights by their exact bit
patterns, then canonical endpoints. The returned weights retain NaN payloads
and signs. The ordering is identical for adjacency lists and matrices.

## PG-1: the provenance-graph reference (2026-12-18)

* New `pgraph/`, the Python reference for ADJ-PROVENANCE-GRAPH:
  * `pg.py`: the canonical PG-JSON writer, plus a reader that treats its input as
    untrusted. Size and nesting depth are checked before parsing. Duplicate keys,
    floats, NaN and unknown fields are refused.
  * `values.py`: the deterministic quantity, date and duration reader.
  * `verify.py`: verifier checks V0 to V10. It is fail-closed and reports every failure.
  * `lower.py`: lowers a graph to Adj-Lang `node/6`, `value/3` and `edge/6`. It accepts
    only a verified graph.
  * `adj109_view.py` and `.adj`: ADJ109's `fact/7` as a view over the graph, in Python
    and in Adj-Lang.
* 102 tests, 99% line coverage, with a negative control for every check. All 729 ADJ109
  facts round-trip through flat -> graph -> verify -> view. The Adj-Lang view runs
  through the real engine on a fixture, and the rulebook's decision there matches
  Python's.
* Spec sync (ADJ-PROVENANCE-GRAPH): changes to the spec made during implementation:
  * ids are `n<k>` and `e<k>`, ordered by number, with span-less nodes first;
  * a score has one spelling, with no trailing zeros;
  * V4 now lists the containment kinds and says that `Contains` is structural;
  * V5 gains single-valued relation groups;
  * V10 requires the verifier's input to already be canonical;
  * the value JSON shapes;
  * 6.3 gains the setting edge and the default-means-no-edge table. The first draft
    named only the subject and timing edges.


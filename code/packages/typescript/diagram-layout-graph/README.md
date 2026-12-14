# @coding-adventures/diagram-layout-graph

Simple graph layout for the shared diagram IR.

This package is intentionally small and deterministic. It is not trying to
reimplement Graphviz layout. The goal of the first slice is to place nodes and
route edges well enough to exercise the full DOT -> Diagram IR -> PaintScene
pipeline.

Current behavior:

- DAGs get rank-based layered layout
- cyclic graphs fall back to stable insertion-order layout
- nodes are sized from label length
- default nodes provide 60px height and 28px horizontal padding for the 16px
  label style used by the Mermaid image path
- edges are routed as straight segments, with explicit self-loop geometry

## Running tests

```bash
npm test
```

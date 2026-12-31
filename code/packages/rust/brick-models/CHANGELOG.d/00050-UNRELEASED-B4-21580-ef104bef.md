## Unreleased (B4, #21580)

- Models of `port-latch`, `input-sync` and `gpio`, each with its wrong variants and a third
  behavioural oracle.
- The three refuse (release-mode `assert!`) a width outside 1 to 16 instead of computing a wrapped
  mask.


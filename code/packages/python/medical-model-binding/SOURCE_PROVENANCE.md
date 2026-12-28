# F3 extraction

Frozen F3 source epoch d773ce317722b72d7541e5a30c32a96f38ab9b2c2c2df540048bfa4e4e76d8d6
and qualification4d8f6c31cf14ad7d7e0bf04fcfe5413f6d148db02c43b2e81d17e0630a05c089
remain unchanged. The source mechanism is artifacts.py
ccd3ba2a5cc4ca80153a2840d14b2c81e73bd261f5f1dd683b09fdac56a1fc4f.
Strict JSON helpers are independently extracted from F3 inputs.py.

The separately versioned public API additionally bounds candidate/checkpoint
bytes, accepts an explicit pinned raw parent manifest, and rejects bool/nonfinite
selection metadata at its standalone boundary. It is not swapped into active
F3/V6. Numerical shape/finite and audited-parameter identity, complete DEV-only
selection history, runtime/source and capability admission remain upstream.
F3 actual numerical export/loader parity on six TRAIN controls is a separate
private method proof, not a claim this package evaluated any candidate or TEST.
No model artifacts or numerical dependencies are published. Parent #23828;
native provider release remains separately tracked by #23929.

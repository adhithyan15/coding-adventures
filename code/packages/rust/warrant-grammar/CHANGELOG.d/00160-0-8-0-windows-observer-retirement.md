# 0.8.0 — Bounded Windows WX-H worker retirement

WX-H generated runners opt into TF01's preterminal finalizer. On Windows, a
healthy worker is retired using a bounded stop-latch wait, actual thread-handle
completion, and join before the terminal TAP point and evidence manifest.
Intentionally abandoned workers remain detached. Other platforms keep their
prior shutdown behavior. Generated adopter harness regeneration remains a
separate final-source-freeze gate.

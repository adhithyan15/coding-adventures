## Unreleased — Go masked softmax row

- Add bounded binary64 CPU masked softmax and upstream gradient propagation for one row. Preserve small adjoints when probabilities saturate or extreme terms cancel.
- Validate zero mask routes, fully masked rows, extreme values, isolation after failures, reference derivatives and fuzz inputs.

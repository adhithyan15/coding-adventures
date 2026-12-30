## Unreleased — Stable cross-entropy on logits

- Add one-row F64 logit cross-entropy and its detached gradient.
- Preserve small losses and gradients when the target probability rounds to one.

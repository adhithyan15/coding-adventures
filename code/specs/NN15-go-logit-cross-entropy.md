# Go CPU cross-entropy from one logit row

For 1–256 finite F64 logits and one zero-based target, return negative
log-likelihood and its owned logit gradient. This is one example's loss.
Mean reduction scales the row contributions at the caller.

Choose the first largest logit as a pivot. Evaluate each other coordinate's
`exp(logit - pivot)` and sum those terms in index order as the tail.
The loss is `(pivot - target_logit) + log1p(tail)`. The pivot's exponential
is one. Divide each term by `1 + tail` for its probability.
With a pivot target, compute its gradient as `-tail / (1 + tail)` to retain
small representable derivatives. Otherwise subtract one from the target's
probability. A pivot target with zero tail has a positive-zero gradient.
The one-class loss and gradient are both positive zero.

A finite non-target offset may underflow to a zero contribution.
Unrepresentable target gaps or losses return a typed error with a nil
gradient. Shape, target and finiteness are checked before allocating the
result. The numerical policy uses binary64.

Qualification covers the NN15 two-position fixture, independent finite
differences, tiny and underflowed probabilities, large common shifts and
unrepresentable loss. Bounded native fuzzing exercises shape admission
and numerical invariants.

# Scalar Elman forward and training in Rust

The Rust `neural-framework::scalar_elman` module applies one shared
recurrent cell to a single ordered F64 sequence. A model is constructed for
a fixed length of 1 to 1,024 steps. Each prediction, gradient calculation,
or update requires exactly that many input values and an explicit scalar
initial state. The model retains the weights, activation, and configured
length between calls.

## Forward and reverse

At step `t`, evaluate the two products, sum them, then add the bias and
apply the selected existing framework activation:

```text
z[t] = (input_weight * x[t] + recurrent_weight * h[t-1]) + bias
h[t] = activation(z[t])
```

Prediction returns the last state. The half-square loss is
`0.5 * ((h[last] - target) * (h[last] - target))`. Its upstream derivative
at the final state is `h[last] - target`, with no direct loss at earlier
states. Save the previous state, preactivation and state needed by the
reverse walk. For each step from last to first:

```text
delta = upstream * activation_derivative(z[t], h[t])
d_input_weight += delta * x[t]
d_recurrent_weight += delta * h[t-1]
d_bias += delta
upstream = delta * recurrent_weight
```

The final upstream is the initial-state derivative. All three parameter
accumulators start at zero. Reuse the framework's Linear, ReLU, Tanh, and
Sigmoid definitions, including ReLU derivative zero at its kink. Computation
uses F64 operations in the indicated order.

## Validation and update

Reject invalid lengths before inspecting inputs or allocating a tape.
Reject nonfinite parameters, input values, initial state, target, and
arithmetic results, including nonfinite preactivations that a saturating
activation might otherwise hide. Take a strictly positive finite
learning rate and subtract `rate * gradient` from each parameter using
the same pre-update gradients. Verify the candidate parameters and its
forward, loss, and backward calculation on the same example before
committing. Return the pre-update gradient report on success. An error
leaves all previously committed parameters intact.

## Acceptance

Replay the shared ReLU NN09/NN10 three-step fixture and its analytical
gradient, then check a non-saturating Tanh case with independent
central differences. Compare generated bounded sequences against a
forward-mode derivative oracle and check zero recurrent weight, order
sensitivity, invalid lengths and values, and a post-update numerical error
after an earlier successful update.

# Fixed-step vector-state Elman training in Rust

The Rust `neural_framework::vector_elman` module encodes one ordered
F64 scalar sequence with a tanh hidden state. A model has a fixed step
count `T` in 1 through 64 and a state width `H` in 1 through 16. Its
parameters are `H` input weights, an `H × H` row-major recurrent grid,
and `H` biases. Every step shares the same parameters.

## Forward

Supply `T` samples and an explicit initial state of length `H`. Each
step reads the complete preceding state. For output coordinate `j`,
sum the recurrent products in ascending source-coordinate order from
zero, add the current input term, and then add bias:

```text
feedback[j] = Σ_i previous[i] * recurrent_weights[i][j]
state[j]    = tanh((input_weights[j] * sample + feedback[j]) + biases[j])
```

The prediction is the owned final state. Every call starts from the
supplied initial state. A shape error takes precedence over scanning
sequence, initial-state, or target values. Validate finite parameters,
inputs and arithmetic, including intermediate terms that tanh could
otherwise saturate.

## Loss and full backward pass

Supply a target of length `H`. The only loss is half the sum of squared
final-state errors. Seed the final upstream with the prediction minus
target. Walk steps in reverse. At each step let
`delta[j] = upstream[j] * (1 - state[j]^2)`.

- Add `sample * delta[j]` to the shared input-weight gradient of `j`.
- Add `previous[i] * delta[j]` to the shared recurrent gradient at `[i][j]`.
- Add `delta[j]` to the shared bias gradient of `j`.
- Save the sample gradient as `Σ_j input_weights[j] * delta[j]`.
- Pass `Σ_j recurrent_weights[i][j] * delta[j]` to previous-state
  coordinate `i`.

Accumulate over destination coordinates in ascending order. After the
first step, the previous-state gradient is the initial-state gradient.
Return the prediction, loss, all parameter gradients and both input
gradients as owned arrays.

## Bounded transactional SGD

A call retains at most 65 states of 16 elements each. There are at most
288 parameter elements, and each forward/backward evaluation executes at
most `3*T*H*H` recurrent multiply-accumulate terms plus `O(T*H)` work.
The model validates lengths before allocating a tape.

Take a positive finite rate and update all parameters from one
pre-update report. Validate the proposed parameters and the full
loss/gradient computation on the same example before committing. An
update therefore guarantees that another gradient evaluation on that
example is finite. A candidate with finite predictions and loss can
still fail when a reverse state derivative overflows. Every error
preserves the exact prior parameter bits. Success returns the pre-update
report.

Qualification includes independent numerical differentiation of every
parameter and input coordinate, explicit recurrent orientation and
state-history controls, bounded F64 faults, and state retention when a
proposed update fails.

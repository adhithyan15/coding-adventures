# NN10 Go vector Elman training and checkpoints

This CPU profile of the [NN10 recurrent training contract](NN10-recurrent-bptt-labs.md)
uses one scalar input per time step and a vector tanh state. It supports
order-sensitive encoders with shared parameters across a fixed-length
sequence. See [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).

## Model and arithmetic

`NewVectorElman(sequenceLength int, parameters VectorElmanParameters)` returns an
owned immutable Go model. The sequence length T is 1–64 and state width H
is 1–16. The parameter fields are `InputWeights []float64`, `RecurrentWeights Grid`
and `Biases []float64`, shaped H, H×H, and H. `Parameters()` returns detached
copies and `Step()` counts committed updates from zero. Model copies share
read-only parameters.

`Predict(inputs, initial []float64)` returns the owned final state. Both
prediction and training begin with the explicitly supplied H-element
initial state and consume T input samples. For each destination, sum
recurrent products in ascending source order from positive zero:

```text
feedback[j] = sum_i(previous[i] * recurrentWeights[i][j])
state[j]    = tanh((inputWeights[j] * sample + feedback[j]) + biases[j])
```

`Gradients(inputs, initial, target []float64)` returns
`VectorElmanGradients` with `Prediction`, `Loss`, `ParameterGradients`,
`InputGradients`, and `InitialStateGradient`. The loss is half the sum of
squared final-state errors in ascending state order. Seed the final upstream
row with the prediction minus target, then visit each step from latest to
earliest. For a destination j use `delta[j] = upstream[j] * (1 - state[j]^2)`.
Add `sample * delta[j]`, `previous[i] * delta[j]`, and `delta[j]` to the
shared input-weight, recurrent-weight, and bias gradients, respectively.
The sample adjoint sums `inputWeights[j] * delta[j]` over j, and the previous
state adjoint at i sums `recurrentWeights[i][j] * delta[j]` over j. The
adjoints traverse destinations in ascending order. All sums begin at
positive zero and all returned arrays are owned.

Check shapes and all supplied cells before allocating a tape. Each call saves
at most T+1 states and performs O(T·H²) work. Round intermediate binary64
products, sums, differences, and SGD products separately. Refuse any
nonfinite rounded intermediate before subsequent computation, including
before tanh. Tanh uses the native Go math library. The wire preserves
parameter bits, while cross-implementation transcendental rounding can vary.

`TrainStep(inputs, initial, target []float64, rate float64)` returns a new
`*VectorElman`, the pre-update `VectorElmanGradients`, and an error. Its
positive finite step size applies SGD to all parameters at once. Validate
candidate parameters and re-evaluate full gradients on the same example
before returning a replacement. Invalid calls return a nil replacement,
empty report and `ErrVectorElman`, leaving the prior model reusable. The
largest committed step is 2⁵³−1. Restored models at that step can perform
inference and gradient evaluation.

## Wire format

`MarshalBinary()` emits the canonical V1 record. `ParseVectorElmanCheckpoint`
accepts only the complete record. Integer and binary64 words are little-endian.
No dimensions are inferred from the payload. Validate the header's dimensions,
step, and exact byte length before allocating arrays, then reject nonfinite
parameter words. Valid inputs re-encode to their original bytes, including
signed zeros and subnormals. Unsupported versions and nonzero reserved bytes
are rejected. Maximum record size is 2,328 bytes.

| Offset | Size | Field |
|---|---:|---|
| 0 | 8 | ASCII `NVELMVEC` |
| 8 | 1 | Version 1, fixed tanh profile |
| 9 | 3 | Reserved zero bytes |
| 12 | 2 | Unsigned sequence length T |
| 14 | 2 | Unsigned state width H |
| 16 | 8 | Unsigned committed SGD step |
| 24 | 8·H | Input weights |
| 24 + 8·H | 8·H² | Recurrent weights, source row first |
| 24 + 8·H + 8·H² | 8·H | Biases |

The model record contains no paths, program, hidden-state tape, dataset,
initial state, or optimizer schedule. A caller supplies the next example
and learning rate, using the committed step to choose its schedule.

## Transfer and publication

`ReadVectorElmanCheckpoint(io.Reader)` consumes a caller-supplied stream to
EOF. It pulls at most 2,329 bytes, including a possible extra byte to detect
trailing data. Short reads and a final read containing bytes and EOF are
valid. Reject impossible counts and stop after 100 empty non-EOF reads.
Invalid wire records and transfer failures return no model with
`ErrVectorElmanCheckpoint`. Actual reader errors remain discoverable with
`errors.Is`. The caller controls reopening or rewinding after a failure and
can retain its currently loaded model.

`TrainStepAndPublish(inputs, initial, target []float64, rate float64,
replace func([]byte) error)` builds and serializes the replacement one time,
then calls `replace` once. The call transfers an owned byte buffer independent
of both models. The caller-supplied synchronous callback must implement atomic
replacement: publish the whole record on success, preserve the prior record
on error. The previous model is always unchanged. A callback failure is
passed through and no replacement/report is returned. Callers assign the
returned replacement only on success. The model library owns no filesystem
path or ambient storage. Writers coordinate externally and serialize competing
updates to a shared destination.

Qualification exercises independent scalar reference and central differences,
shared-gradient and orientation faults, exact external golden wire, malformed
records, short/failing streams, failed publication while an old file and
runner remain usable, native fuzz, and fresh-process byte-exact continuation.

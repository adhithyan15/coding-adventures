# Ruby CPU training for vector Elman networks

## Architecture

A fixed sequence of 1 to 64 scalar observations updates a vector of 1 to
16 tanh states. Each example starts with a zero vector. At each time step
the preactivation of destination j is its input weight times the scalar
observation, plus its bias, plus a sum over the previous state. The recurrent
kernel is row-major in source-then-destination order. Readout is the final
state, and the loss is one half of the sum of squared final-state errors.

Ruby's `CodingAdventures::NeuralFramework::VectorElman` owns a flat F64
parameter vector. The parameter order is input weights, recurrence, biases.
`predict(sequence)` returns an owned final state. `gradients(sequence, target)`
returns the pre-update prediction, loss and complete parameter adjoints.
Backpropagation visits states in reverse sequence order and includes all
recurrent contributions. `train_step(sequence, target, rate)` applies a
positive finite SGD rate and advances the update cursor after reevaluating
the candidate on the same example. Committed parameters and cursor change
together. Concurrent training calls on one model are serialized; inference
and checkpoint encoding read one coherent snapshot. Any failed call leaves the
prior model and cursor valid.

## Portable checkpoints

`checkpoint_bytes` and `from_checkpoint_bytes` use the vector Elman V1
format shared with the Go and Rust framework lanes. A record has eight
ASCII magic bytes `NVELMVEC`, one version byte `1`, three zero reserved
bytes, little-endian unsigned 16-bit sequence length and width, and a
little-endian unsigned 64-bit cursor no larger than 2^53−1. Little-endian F64
parameter words follow the 24-byte header. The exact record length is
24 + 8 × width × (width + 2), at most 2,328 bytes. The reader accepts one
in-memory String with exact extent and finite words. It retains their
binary64 bit patterns, including signed zeros and subnormals. It accepts
no continuation schedule or environment-dependent data.

The fixture's caller chooses targets, examples, and SGD rates. Cross-language
inference compares the same ordered features and parameters within a
stated absolute tolerance. A Ruby process reloading its own bytes must
produce the same subsequent checkpoint with the same ordered schedule.

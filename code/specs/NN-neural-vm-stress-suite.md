# NN — Owned synthetic Neural VM stress suite

The Python suite exercises the public training and forward paths with generated
owned scalar data. It reads no dataset files. This is a development workload for
[#23778](https://github.com/adhithyan15/coding-adventures/issues/23778).
NN59 producer qualification is tracked separately in #21367.

## Fit workload

The public `neural_vm_stress.run_fit(index)` accepts exact integers 0 through 199
and returns one independently initialized completed fit. Case ID
`nn58-affine-NNN` has three zero-padded digits. A fixed Cartesian grid combines
20 slopes and 10 intercepts. Each ID also determines the initial parameter
values, finite positive learning rate, cyclic order, and checkpoint position.
There is no randomness. Each fit has 200 squared-error SGD updates over forty
passes of five ordered scalar inputs. Owned validation inputs lie between
training inputs and enter inference only.

Compile the exact NN58 scalar affine graph. Seed the gradient buffers with
small nonzero values at the first update. Independently check prediction,
squared error, current and accumulated gradients, parameter updates, buffer
reset, and cursor at every primary update. Canonical serialization at the split
continues from a fresh restored state over the remaining schedule. The replay's
final snapshot must be byte-identical. Compile a separate frozen legacy graph
with the resulting coefficients. Its ordered validation predictions must agree
with the scalar equation within absolute 1e-12. Require learned slope and
intercept to agree with authored values within 1e-4 and compare validation MAE
to the training-mean baseline.

One returned record binds configuration, ordered inputs, label/split identities,
configured and replay update counts, both snapshots and their SHA-256 digests,
learned coefficients, validation predictions and metrics, and a bounded trace.
The trace retains five checked updates at 1, 2, checkpoint, first resumed
position, and final. Each entry retains prediction, loss, current and
accumulated gradients, and post-update parameters. Report counts per case.
Replay updates and benchmark repetitions do not constitute additional fits.

## Forward workload

The public `neural_vm_stress.run_forward(index)` accepts exact integers 0
through 23. These cases are static authored topologies and are counted
separately from training. The grid varies activation, depth, and width,
includes multiple outputs, parallel weighted edges, skip edges and an
empty weighted sum. Each compiled graph is evaluated at three fixed ordered
two-variable inputs. Compare both output names and their values to the
standalone scalar calculation within absolute 1e-12. Return topology,
activation, output values, and bytecode operation coverage.

Both entry points reject out-of-range values and booleans before constructing
a graph. Checks raise without returning a completed record on drift. Use the
package's explicit BUILD suites and the installed wheel to execute the same
workload. The library owns no ambient services. Timing, peak memory,
source/wheel identity and artifact persistence belong to the invoking process.
The workload is synthetic validation of the exercised APIs and arithmetic.

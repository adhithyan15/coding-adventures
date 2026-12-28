# Gold byte-boundary weight contract

This stdlib-only library prepares bounded immutable loss weights from explicit
UTF8 source bytes and gold BIO/attribute labels. It is not a model, optimizer,
data reader, decoder, selection gate or permission to train.

`boundary_weights(source, labels, alpha)` retains B-byte weight8, other supervised
BIO weight1, padding0. Add alpha (finite0..8) to every byte in the final inside
UTF8 character and first immediately outside O character of every gold span.
Adjacent B is not outside O. Alpha0 exactly matches the old weights; no span
trimming or character splitting. Reject malformed BIO/UTF8, labels, budgets.

`prepare(sources, labels, alpha)` handles1..128 rows, context<=128, exactly BIO
plus seven attribute heads. Gold attribute labels exist exactly on span bytes;
all seven retain original unit/zero weights. No self predictions are accepted.
Frozen plans contain only head names and tuple weights. `head_losses(plan,
evaluate)` calls the injected numerical consumer once per head, preserving
opaque NumPy/JAX-like results without tracer casts or backend discovery. The
consumer computes each weighted mean cross-entropy and owns numerical checks.
No filesystem/network/clock/environment/random/native services are acquired.

Qualify source/gold/UTF8/padding/bounds, alpha0 and unchanged seven-head masks
with stdlib controls and>=95% branch/line coverage. Separately qualify actual
JAX TOY-LOGIT value/gradient parity against the frozen reference, including all
seven attribute losses and alpha0 base loss. No model parameter or optimizer
updates, TRAIN/TEST reads or network inference are authorized.

This same-parameter/schema objective hypothesis addresses boundary retention;
it does not establish a cure for confidence withholding, clinical reliability
or accepted model quality. Keep all original gates and remaining router budget.
Reader grounded typed facts feed ADJ compilation and CPU rule traces; do not
train a neural exam answerer. Root issues:23823,23824.

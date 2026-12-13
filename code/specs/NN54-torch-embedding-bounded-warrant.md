# NN54: Bounded Warrant Model for Torch Embedding

Status: executable abstract model for the Python `ml-framework-torch` embedding
lookup and scatter-add contract. This specification is not bound to Python
source and does not establish source equivalence.

## Abstract domain

The model projects one coordinate from a four-row embedding table. A row is a
mathematical integer. `lookup` selects one of four scalar integer weights.
`scatter` computes one destination coordinate from three `(row, gradient)`
pairs. Inputs use Warrant `Int`; the model uses unbounded mathematical integer
addition. The TypeScript Warrant property generator samples signed 64-bit
integers, but the sum of several samples may lie outside that range. This
abstract arithmetic does not specify Python floating point rounding, tensor
dtype overflow, or all possible `Int` values.

## Operations

`lookup(row, w0, w1, w2, w3)` returns `Ok(w[row])` for rows 0 through 3 and
`Err(EmbeddingError.INVALID_INDEX)` otherwise.

`scatter(row, i0, i1, i2, g0, g1, g2)` returns the sum of every `gk` whose
`ik == row`, provided `row`, `i0`, `i1`, and `i2` are all in 0 through 3.
Otherwise it returns `Err(EmbeddingError.INVALID_INDEX)`. Repeated indices add
their contributions; unmatched rows return zero.

The Warrant models define the abstract result. Ground examples pin valid,
repeated, unused, and invalid cases. Seeded property claims compare each model
with separately implemented TypeScript host operations. The host lookup uses a
four-element tuple selection; host scatter uses an imperative loop over its
three pairs. Neither host operation evaluates the Warrant model.

## Evidence and limits

The local validator parses the package-owned `.warrant` file and runs its ground
examples and seeded PROPERTY claims through the TypeScript `warrant-compiler`
evaluator. Targeted mutants (last-write-wins for repeated indices and an
off-by-one destination row) must falsify the relevant model claim. These checks
exercise only the abstract Warrant evaluator and its independent host adapter.
They are not fuzz tests, a type-check, a SAT proof, or evidence that Python
source implements this model. CI does not currently invoke the local validator;
the package BUILD remains Python-only so it does not acquire an undeclared Node
toolchain dependency.

This projection does not cover tensor rank, shape, device, dtype, ownership,
autograd graph behavior, malformed Python types, or resource behavior. The
Python package's own tests remain the evidence for those implementation
behaviors. The invalid-index result here is an abstract Result contract and
does not specify Python exception translation.

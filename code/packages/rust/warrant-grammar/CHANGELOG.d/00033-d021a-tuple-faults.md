### Added (VOS-D021a)

- Added opt-in, operation-scoped tuple and record successor faults for exact plain `(Out, State)` results. Variant predecessor values are emitted as bounded typed literals, including signed minima, without runtime domain enumeration. The generated runner validates exact D021a operation/fault membership before dispatch; the compiled fixture checks honest-to-faulted natural successors, peer-operation isolation, a zero-argument direct-record initializer, and nominal state-type guards. Contract/adopter migration remains D021b after D005.

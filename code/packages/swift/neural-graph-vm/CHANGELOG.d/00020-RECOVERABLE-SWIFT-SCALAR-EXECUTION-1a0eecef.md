
## Recoverable Swift scalar execution

- Swift scalar inference throws `NeuralGraphVMError.missingValue` when an input or register is absent.
  It reports duplicate bytecode edge IDs as `duplicateEdge`. Callers can retry after an error.

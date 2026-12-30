- Tests: the unit is checked exhaustively over all 2^10 inputs (the enumerated count is asserted):
  192 vectors against `ingotg1-isa`, 832 against a plain restatement of its mux priority, every `MaskFault` is rejected, and a single-cell mutation
  sweep leaves no survivor.

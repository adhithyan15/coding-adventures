### Enforce backend shape ceilings during placement

- Apply each profile's inclusive tensor rank and dimension limits to operation
  operands and results before greedy or uniform placement.
- Enforce the same limits during CPU fallback while preserving existing
  operation and result-dtype filtering.

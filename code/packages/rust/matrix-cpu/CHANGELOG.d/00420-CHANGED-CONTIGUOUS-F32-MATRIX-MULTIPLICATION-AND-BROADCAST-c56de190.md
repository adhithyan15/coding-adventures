### Changed — contiguous F32 matrix multiplication and broadcast

The CPU evaluator reuses left matrix operands across contiguous output columns
while maintaining the original binary32 accumulation order for every dot
product. Broadcast copies contiguous byte blocks and repeats whole blocks where
all preceding dimensions expand. No matrix IR or executor ABI changes are needed.

---

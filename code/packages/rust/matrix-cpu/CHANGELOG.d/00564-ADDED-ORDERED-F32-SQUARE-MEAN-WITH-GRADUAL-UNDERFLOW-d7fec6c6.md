### Added — ordered F32 square mean with gradual underflow

The opt-in CPU evaluator rounds each square, each ordered addition and
the final division to nearest-even using integer arithmetic. It supports
128 or 144 little-endian F32 words and reports extent, non-finite input
and intermediate overflow errors.

---

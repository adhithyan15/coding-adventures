# MX04 — Borrow CPU MatMul operands during dispatch

Resolve both operand buffers in the existing lookup order and borrow their
resident byte slices until the MatMul evaluator returns. The CPU endpoint
holds its storage lock during dispatch. The evaluator reads those bytes and
writes a separate zero-initialized result, then dispatch copies the result
into the destination using its existing checked write.

A repeated operand ID or a destination sharing an operand's backing still
uses the original operand bytes throughout evaluation. The final write covers
exactly the result prefix and leaves a larger destination's tail intact.
Input validation, short-destination refusal and all dtype-specific evaluator
arithmetic retain their existing semantics.

Compare exact F32 results for distinct and aliased buffers, including a short
destination and a valid retry. Count allocations within an isolated single-op
dispatch. Each borrowed raw operand eliminates one copy of that operand's
byte extent. The evaluator and final destination staging keep their existing
allocations.

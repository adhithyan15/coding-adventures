## Unreleased (nib: void calls are statement-shaped, #24516)

- A call to a declared-void function now lowers to `call` with no destination
  and the `void` hint.  It used to name a result slot with an `any` hint,
  which is invalid IIR: the LLVM column emitted a named `call void` that
  clang rejects, WASM underflowed its operand stack, and the CLR threw
  `InvalidProgramException` at load.  The VM, BEAM and JVM columns tolerate
  the bad shape, so only clr/llvm/wasm failed — every Nib program that calls
  a void function as a statement, including the `spec-example-5` /
  `spec-example-ex5` saturating-accumulator programs (whose oracle is
  `r = 9`, `accumulator = 9`).
- The saturating lowering itself is unchanged: `+?` still clamps at the type
  maximum (`bcd` at 9) via the wide add, `cmp_gt` and conditional move.  The
  miscompile was the call shape around it, not the arithmetic.
- Void-ness is read from the declared signatures collected before any body
  is compiled, so forward references resolve.  An undeclared callee
  (reachable only on an unchecked tree) keeps the legacy value shape.

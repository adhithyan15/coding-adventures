## Lower scalar forward bytecode to native MatrixIR columns

Add a pure bounded lowering into batched F32 MatrixIR with ordered named
bindings, scalar constants and broadcasts, affine arithmetic, ReLU and
tanh. Callers retain placement and execution authority.

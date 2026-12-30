## Lower Rust dense forward layers to native F32 MatrixIR

Compile validated linear and tanh DenseNetwork layers as batched F32
MatMul, bias broadcast and Add, and optional Tanh. Preserve the portable
checkpoint and let callers select and execute the native backend.

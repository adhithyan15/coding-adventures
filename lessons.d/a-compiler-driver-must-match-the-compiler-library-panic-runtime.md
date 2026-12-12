---
category: Rust
---

# A compiler driver must match the compiler library panic runtime

The fixed trusted driver initially inherited panic=abort from the codec/native
fixture profiles. After resolving split metadata/dylib linkage, Rust1.100
refused because its compiler library links panic_unwind. Specify panic=unwind
only for this separately bounded trusted compiler-driver build and record that
invocation; preserve every earlier profile's panic=abort policy. A trusted
compiler tool's ABI is not the published artifact's compilation context.

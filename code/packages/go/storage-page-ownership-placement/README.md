# Storage page ownership placement

`CellID` maps a candidate page in a managed relative range to the corresponding
cell in a disjoint range inside the same validated data reservation. The range
checks use remaining capacity before forming interval ends, and touching ranges
are allowed. The operation is pure and performs no device I/O.

Run the three commands in `BUILD` or `BUILD_windows` from this directory.

## ISOLATE SELECTED METAL GRAPH BUFFERS

### Added

- Run bounded F32 MatrixIR graphs on a selected Metal device using a private
  buffer store. A materialized literal in an untouched physical allocation
  can skip the host fence before its write while retained encoders continue
  to own any retired resources they reference.

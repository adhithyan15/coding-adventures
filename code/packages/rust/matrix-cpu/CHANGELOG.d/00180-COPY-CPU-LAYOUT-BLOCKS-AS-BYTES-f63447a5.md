## Copy CPU layout blocks as bytes

Copy contiguous row-major blocks for Slice and Concat. Broadcast maps
prefix offsets without coordinate allocations and repeats a single source
block when possible. All three preserve dtype bytes and empty shapes.

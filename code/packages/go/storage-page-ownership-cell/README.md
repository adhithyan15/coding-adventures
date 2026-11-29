# Storage page ownership cell

This package encodes one page lifecycle state in a fixed-width, generation-bound
DBRF cell. Relative page identity is carried inside the frame, so a cell copied
to another page is refused. The zero lifecycle state has the unique all-zero
vacancy representation; initialized cells have a canonical zero-padded tail.

The package is a pure codec. It does not allocate pages or publish ownership.
Run the three commands in `BUILD` or `BUILD_windows` from this directory.

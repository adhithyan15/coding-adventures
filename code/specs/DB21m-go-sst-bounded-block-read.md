# DB21m — Read and check one SST block within a bounded file region

Add a standalone Go reader for one stored block from an io.ReaderAt. Accept a
typed block handle and the exclusive upper byte of its file region. Resolve
the complete physical extent through the checked extent package before
allocating temporary storage or calling the reader. Use the exact requested
offset and complete framed length. A nil reader returns a typed reader error before allocation. The operation performs no writes.

Forward reader errors on incomplete reads and return a typed short-read
failure if a short read was reported without an error. A full read may carry
io.EOF at the boundary. Forward other reader failures. Validate the full
uncompressed trailer, including its checksum and type, using the checked
trailer decoder. Return an owned payload on success and no bytes on failure.

Verify exact reads with real byte-backed file views and traceable read
boundaries. Check typed invalid extents with no read, full-at-EOF, short and
faulting reads, shape/type/checksum errors, exact final extents and detached
retries. Check both build recipes, race, guided fuzz, mutation controls,
Linux/386 execution, Windows compilation and the exact dependency graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846

# MX04 — Owned Metal page widening

The optional macOS `owned-page-ingress` feature in `metal-compute` imports
one anonymous VM page into a selected Metal device. The application fills a
nonempty, even-length prefix before the import. The page owns its native
mapping and the unused tail is zero-filled. Metal wraps the existing mapping
through its no-copy constructor. The path accepts packed little-endian binary16
or bfloat16 words and widens them into an existing, distinct F32 Metal buffer.

The owner takes an available page-byte budget. It refuses before allocation
if a full runtime page does not fit, if a page or receipt already occupies
the slot, or if the logical prefix is out of range. A page generation is
checked at each operation. No file, raw pointer, buffer handle, or mutable
mapped view escapes the owner after import. The adapter validates the native
device identity and the exact expanded extent before recording work on a
retained, checked command buffer. The logical element count bounds the
shader, including when the packed input occupies only part of the page.

Exactly one widening may complete for the imported page. The bitwise shader
preserves finite values, signed zeros and signed infinities. It maps NaN
inputs to canonical positive quiet F32 NaN. A failed or indeterminate GPU
completion publishes no successful result. A caller may retire after a
definitive terminal error. An indeterminate command blocks explicit retirement.

Retirement drops the owner's native buffer reference. A native deallocator
callback must match the same address and extent, and the OS unmap must succeed
before the page charge is released. A remaining native reference leaves the
page charged after retirement was requested. Reading its disposition does
not repeat release. A settled receipt occupies its slot until acknowledged.
Dropping the owner never unmaps beneath outstanding Metal references. A nil
constructor reclaims its unwrapped page. If reclamation fails, the owner
keeps a charged receipt.

The ARC shim is private and is compiled only for this opt-in macOS feature.
Default builds do not invoke the shim toolchain. The page charge is the
imported VM extent. It does not include physical allocator residency, the
separately owned expanded allocation, or backend scratch. MatrixIR types,
wire formats, existing buffers and default command paths are unaffected.

Verify both formats on a real Metal device, including partial pages, raw
exceptional words and narrow subnormals. Test exact extent refusal before
dispatch, constructor refusal, matching asynchronous retirement after an
extra native reference, repeat settlement and stale generation rejection.

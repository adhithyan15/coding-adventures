### Fixed — a kernel name wins over a sibling export of the same name (#23294)

A bare `Column` inside `mosaic-pkg-grid` mounted the package's `Column`
component. It is the kernel container; the component is `pkg::P::Column`.
`Input` and `Scroll` join `KERNEL_PRIMITIVES`, which is now pinned to the
layout compiler's roster.

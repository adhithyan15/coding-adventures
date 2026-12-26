### Changed — a tag that is both a primitive and a sibling export is refused (#23294)

Inside a package that exports a component with a kernel name (`Column`,
`Input`), a bare tag of that name could be read either way; a callee layout
that writes one is now an error naming both readings. `Input` and `Scroll`
join `KERNEL_PRIMITIVES`, which is pinned to the layout compiler's roster.

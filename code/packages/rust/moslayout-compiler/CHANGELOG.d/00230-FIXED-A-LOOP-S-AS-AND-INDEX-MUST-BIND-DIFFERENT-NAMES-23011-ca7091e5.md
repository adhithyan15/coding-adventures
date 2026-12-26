### Fixed — a loop's `as:` and `index:` must bind different names (#23011)

`as: note-type , index: noteType` (also `row` / `Row`, `a-b` / `aB`, `row` /
`row`) compiled and emitted `.map((noteType, noteType) => …`, a JavaScript
syntax error at the consumer's build. The two are now compared as emitters
bind them and refused with `InvalidPrimitiveUsage`, naming both. An inner
loop may still rebind an outer loop's name.

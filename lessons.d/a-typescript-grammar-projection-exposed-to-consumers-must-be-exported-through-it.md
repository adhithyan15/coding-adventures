---
category: TypeScript / JavaScript
---

# A TypeScript grammar projection exposed to consumers must be exported through its owner package entry

A runtime import such as `@scope/lexer/src/_grammar.js` can typecheck because
TypeScript maps the `.js` specifier back to a neighboring `.ts` source file. A
Node test loader or published package still looks for a real `_grammar.js` file
at that package subpath and fails.

When another package needs a committed compiled projection, export it from the
owning lexer package's normal `src/index.ts` entry. That keeps the projection
owned by its grammar package and lets its relative `.js` import use the same
loader/build path as the lexer itself. Give version-specific projections
version-specific export names. Verify both `tsc` and the actual runtime consumer;
a successful typecheck is not proof the subpath exists at runtime.

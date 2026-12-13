---
category: CI & GitHub Actions
---

# A dependency added to a site's Linux BUILD must also be installed by its BUILD_windows

#21142 made the products site depend on `forme-doc-syntax-highlighter`. It
added the install lines (`json-lexer`, `typescript-lexer`, and the
highlighter's `npm ci && npm run build`) to `code/sites/products/BUILD`,
but not to `BUILD_windows`. Main stayed green because no Windows run had
rebuilt the products site since. The next PR that touched products
(#21203) failed `build (windows-2025)`: `forme build` could not import
`forme.config.ts`, because the highlighter's `src/grammars.ts` could not
find `@coding-adventures/lexer`. Nothing had run `npm ci` in the
highlighter on Windows.

`code/scripts/audit_build_windows.py --check` passes for this drift: it
does not compare the install lines of a sparse Windows front with its
Linux BUILD.

**Fix:** mirror the new install lines, and the `deps=` header entries, in
`BUILD_windows`.

**Do differently:** when a change adds a `file:` dependency to a site or
package that has a `BUILD_windows`, edit both files in the same commit.
Test it on Linux by deleting the new dependency's `node_modules` and
`dist`, then running the build: it reproduces the Windows failure
exactly.

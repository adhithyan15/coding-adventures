---
category: BUILD files & dependency management
---

# Every platform-specific TypeScript BUILD must prepare its own local prerequisites

The Windows CI build for `typescript/programs/engram-electron` failed BUILD/CI
validation with `typescript/test-bootstrap` missing from the standalone
prerequisite references. The generic `BUILD` installed and built that local
package before `engram-app`; `BUILD_windows` installed `engram-app` without
preparing its transitive `@coding-adventures/test-bootstrap` dependency. Each
platform-specific recipe replaces the generic recipe, so commands in `BUILD`
do not carry over to `BUILD_windows`.

For local TypeScript dependencies used by a platform recipe, include their
install and required build steps in that recipe, in dependency order. To
exercise a Windows recipe with a host validator that selects only the host's
platform, use a disposable scratch checkout or a temporary host-platform
recipe alias when no such file already exists. Remove only scaffolding created
for that check; do not overwrite or delete an existing platform recipe.

---
category: TypeScript / JavaScript
---

# Run the project TypeScript compiler instead of resolving an unrelated npx package

The Forme landing-page work invoked `npx tsc --noEmit` from the repository
root rather than the owning TypeScript project. With no local TypeScript
compiler there, npm resolved the unrelated `tsc@2.0.4` placeholder package;
the invocation did not type-check the site. Unqualified tool resolution also
adds an unnecessary package-registry trust decision to a verification step.

Run the installed compiler explicitly from the owning project, for example
`node node_modules/typescript/bin/tsc --noEmit` in `code/sites/products`.
Use that project's reviewed dependency setup first. A command's familiar
name does not prove which package supplied it, and a placeholder's output
must never be reported as a successful type check.

---
category: Testing & coverage
---

# A sparse package test must materialize every repository path it reads

A full TypeScript package test can read tracked repository inputs outside the
package even when its BUILD dependencies are present. In the sparse
warrant-corpus worktree, tests/v2/subject.test.ts opened
code/packages/typescript/ct-compare/evidence.bindings; the file was omitted
from the sparse view, so Node failed during module evaluation before
registering that test file's subject controls. The npm install, bootstrap
build and tsc gates had passed, while three independent package tests also
failed.

Before a full package run, audit actual imports, file reads and copied source
roots, then materialize the exact Git blobs and include them in the pre/post
input inventory. A sparse-view omission is a test setup failure, not an
absent repository source or a product failure.

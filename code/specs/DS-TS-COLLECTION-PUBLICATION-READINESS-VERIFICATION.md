# TypeScript collection publication readiness audit

## Scope and method

This is an artifact and consumer audit, not a release. It pins six durable warehouse refs against `origin/main@e839d849118437ba45b9c0d3f66885127b6a2be8`. Each package was checked out from its exact ref in a separate sparse worktree, built with its own `BUILD`, packed after build, and installed into a fresh directory outside the repository. The consumer used Node 24.22.3, npm 11.19.1, and strict TypeScript with `module`/`moduleResolution: NodeNext`, `noUncheckedIndexedAccess`, and `skipLibCheck: false`. This audit does not replace the packages' model, fuzz, SAT feasibility, security, or hosted CI evidence.

| Package | Exact source ref and package tree | Version; runtime dependency | Packed SHA-256; standalone strict consumer |
|---|---|---|---|
| DynamicArray | `cf0ca160bf839f48feeb43c39f5ea82bb58e667a` / `b08b804409845f356980a833c5ae3ff2ad926e3e` | `0.1.0`; none | `aca00d12441fa64cba51f2fc71f063e940135aca052ac1333798aa95624835c7`; pass |
| LinkedList | `610d5706f2d064e157f6898a0ca2c8a79f14758b` / `ee61e3e8a468b4e8fade6a5b398f518a650d5caf` | `0.1.0`; none | `1f95e8b235133aab282367d380aab81f524d6ccb6267edfe5e8244a07f7ebeb2`; pass |
| RingBufferDeque | `e6e1ad418ac91ed921a693d4816d23b4506911ea` / `fe9fe6f0f8614c670b400d4a5edc058203af6f43` | `0.1.0`; none | `16826e5a07faf38beceb8266f0efb8c5a77bc4b7a8428710d39b661b958f4856`; pass |
| Stack/Queue | `9b2a00f18e5b0f1876f832388b92a11c088f1107` / `affb482291dd5b5a405306c2f8adb782321209a3` | `0.1.0`; none | `b72fab1d39bd992635bbe9a059ba5e6021479cad09cb2c37fdc461ba2a2b9e45`; pass |
| HashMap (open addressing included) | `00c4acc32a2289dfc945ecb94926cbbf5aa1788c` / `d3fd8e9f2274da6af6640b8d6debd89fed8583d4` | `0.3.0`; none | `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467`; pass |
| HashSet (mutable adapters included) | `88edf8e65535debcd21b60f712501812096e09db` / `6bd4f48742f4727c727c0b7f86a7e2e4c9412001` | `0.1.0`; `@coding-adventures/hash-map: file:../hash-map` | `ccd2af965157a216cc11f92d3e957a3c26b8d6999b4ec123ba75c492641a55c7`; **fail alone** |

All six manifests declare ESM and an `exports["."]` import/type pair targeting `dist/index.js` and `dist/index.d.ts`; those files were present in their tarballs. Built runtime JavaScript has no external package import in the first five packages. HashSet's `dist` imports `@coding-adventures/hash-map`; its tarball preserves the local `file:` runtime dependency. LinkedList's `file:../dynamic-array` and HashMap/HashSet's `file:../test-bootstrap` occur only in development dependencies. They were present in the source build closure but did not need to be installed by the five passing runtime consumers.

The six exact-source `BUILD` gates passed, respectively: 13, 13, 9, 5, 29, and 17 tests. The packed standalone consumers compiled and ran representative DynamicArray, both linked lists, deque, Stack/Queue, and HashMap table variants. The isolated HashSet-only install exited zero but left `@coding-adventures/hash-map@file:../hash-map` **UNMET** in `npm ls --all`; strict compilation reported `TS2307` from `mutable-hash-set.d.ts`, and importing the package raised `ERR_MODULE_NOT_FOUND`. A separate manifest explicitly installing both local HashMap and HashSet tarballs compiled and ran immutable and both mutable set variants, but `npm ls --all` still marked the nested `file:../hash-map` resolution invalid. This is a package dependency metadata defect, not evidence that the set algorithms fail when their dependency is supplied.

The HashSet source has `CHANGELOG.md`, while its `files: ["dist"]` tarball omits it; npm included README automatically. The other five tarballs contain README and CHANGELOG. Only Stack/Queue's tarball contained a `LICENSE` file. License metadata says MIT, but this audit did not assess legal sufficiency. Anonymous read-only `npm view` against the public npm registry returned `E404` for all six package names. That lookup does not establish namespace ownership or private-registry state, and no registry write, tag, or publish was attempted.

## Prioritized release work

1. **P0 — Fix HashSet's runtime dependency.** Choose a published compatible HashMap semver range instead of `file:../hash-map`, update the lockfile and release order, and gate on a clean standalone tarball install, `npm ls --all`, strict NodeNext compile, and runtime imports for immutable and both mutable sets. Preserve monorepo build reproducibility without leaking local paths into the artifact.
2. **P1 — Define and verify the release closure.** Confirm ownership/permissions for the `@coding-adventures` npm scope and decide version compatibility (HashMap is `0.3.0`; the other five are `0.1.0`). Pin artifact checksums and dependency closure in the release workflow, then repeat consumer checks against actual candidate artifacts before any publish. Anonymous `E404` is a visibility observation, not permission evidence.
3. **P2 — Make packed documentation consistent.** Include HashSet's changelog in its tarball; review whether each package should ship a license text file and migrate monolithic changelogs to the repository's sharded policy as a separate source change. Reinspect `npm pack` contents after those edits.

No package publication, merge, hosted CI, registry ownership, or universal verification claim follows from this local audit. Independent Luna source/security review passed at exact staged tree `8df7f24494dbd30f4ab77a4f98da938ba839bf06`; remote verification awaits commit/upload.

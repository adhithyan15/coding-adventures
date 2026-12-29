# TypeScript HashSet release-candidate verification

## Scope

This item repairs the separately consumable **candidate artifact**, not the
source package's local build manifest. It starts with spec-only commit
`11f2937e3f728eeb7013dd6b4efc550d3343f3b8` on durable HashSet
`warehouse/typescript-mutable-hashset-latest-stack@88edf8e65535debcd21b60f712501812096e09db`.
The independent publication audit at
`warehouse/typescript-collection-publication-audit-main@aeb5cc0cdab42eec19d66e4843b70a606fc316c9`
found that raw HashSet `npm pack` leaks `file:../hash-map` as a runtime
dependency. Source `package.json` and `package-lock.json` retain that link so
local `npm ci`/`BUILD` continue to work; raw `npm pack` is explicitly marked
unsuitable for release.

`npm run pack:release-candidate -- --output-dir <directory>` creates a fresh
staging directory outside the source package. It requires built entry points,
the expected source dependency closure and HashMap source version `0.3.0`,
copies only regular built `dist` files plus README/changelog, and writes a
whitelisted public manifest with sole runtime dependency
`@coding-adventures/hash-map: ^0.3.0`. It rejects unexpected source runtime
dependencies, local link schemes in the public manifest, symlinks/nonregular
release inputs and staging inside the source package. It does not mutate the
source manifest/lockfile, publish, or tag. `npm pack` must target the returned
staging directory.

## Local evidence

On Node 24.22.3, source HashSet `BUILD` passed 17 existing tests (100% line,
branch, and function coverage) and six staging tests, including unknown
runtime dependency, unreviewed public export, wrong HashMap version, missing build, nested output, and
symlink negative controls. HashMap `BUILD` passed 29 tests (96.66% lines,
95.89% branches). `lessons.py validate` passed 3,434 shards. The source
lockfile had no diff. A raw source tarball still declares `file:../hash-map`;
the staged candidate tarball instead declares `^0.3.0`, includes built JS and
types plus README/changelog, and contains no local dependency link.

| Artifact | SHA-256 |
|---|---|
| Exact durable HashMap `0.3.0` tarball | `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467` |
| Staged HashSet `0.1.0` candidate tarball | `1e85a66cccdce29e990b32d2611f41e33fb8a3b4818f2a6ab5820b71268f7a83` |

`test:release-candidate` is now part of HashSet `BUILD` and `BUILD_windows`.
It verifies the exact HashMap tarball checksum, serves its metadata and bytes
only from a temporary `127.0.0.1` npm registry, and runs `npm install` with
**only** the staged HashSet tarball in an empty consumer and a fresh cache.
`npm ls --all` showed HashSet `0.1.0` -> HashMap `0.3.0` with exit zero. Strict
NodeNext TypeScript compilation and runtime checks passed for immutable
`HashSet`, `OpenAddressingHashSet`, and `SeparateChainingHashSet`. A second,
separate cache and loopback registry omitting HashMap made installation fail;
the request log confirmed npm asked for HashMap. This positive/negative pair
checks artifact metadata and dependency closure, not a public registry.

From a metadata-complete checkout with all 203 `cabal.project` files,
`sync-boundary --check` passed with unchanged boundary digest
`e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`.
`validate-corpus` passed 210 cases and 328 files. Go 1.26.1
`TestBuildToolPortConformanceSelectorsStayIndependent` passed. A disposable
full checkout at staged tree `34298182398b8c25af2d7478a029db0ec4664bc3`
ran the Go build tool with normal BUILD-file validation and
`-emit-plan -diff-base 88edf8e65535debcd21b60f712501812096e09db`:
6,534 packages discovered, one directly changed and ten affected, orphan
checks OK (29 pending exemptions); neutral build-tool conformance and optional
Java/Kotlin/Dart port conformance were all false. No selector-validation
bypass was needed. Only receipt wording changed after that run; selected source paths are unchanged. `BUILD_windows` command ordering was
reviewed but was not run on Windows. No SAT/SMT statement is added for this
packaging transformation; the collection's bounded model/replay evidence is
separate. Independent Luna correctness/security review passed at exact staged tree `282ae222f65e29a7189bdf1250931ba252b88081`; remote verification awaits commit/upload.
No public npm package, scope ownership, hosted CI, PR, merge, or registry
publication is claimed.

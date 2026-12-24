---
category: TypeScript / JavaScript
---

# A Node builtin import in a TypeScript package needs a direct @types/node devDependency, and a hand-written node.d.ts hides the gap until the builtin is one the checker knows

`test-bootstrap` typed `node:test` with its own `src/node.d.ts`, so `tsc` passed
with no `@types/node`. Adding `import ... from "node:async_hooks"` failed
"Repo-wide metadata contracts" with `NODE_TYPES_NOT_OWNED`. `node:test` had not
tripped it only because `test` is not in the checker's `NODE_BUILTINS` list.

The fix is an `@types/node` devDependency and the matching lock entry. A
`*.host.ts` file is not exempt: the check covers every file under `rootDir`.

Run `python3 -m unittest discover -s code/scripts/tests -p
test_typescript_tsconfig_portability.py` on a full checkout after adding a
`node:` import. A sparse checkout reports unrelated `JSON_INVALID` errors.

### Make toStrictEqual strict, isolate the node modules, gate coverage per file

- **Behaviour change (#22601):** `toStrictEqual` was an alias of `toEqual`. It now compares prototypes, tells `null` from `undefined`, sees array holes, compares own enumerable keys only (symbols included), and compares typed-array subclasses, dates, regexps, URLs, buffers, errors, maps and sets by content. A test that passed only because the two were the same now fails.
- **Host files (#22649):** `node:test` is imported only by `src/runner.host.ts` and `node:async_hooks` only by `src/sabotage.host.ts`. `runner.ts` exports `createRunner(host)`; `armSabotage` takes an `AsyncHost`. Existing imports, including the `./runner` subpath, are unchanged. The hand-written `src/node.d.ts` is removed; `@types/node` types the host files.
- **Coverage (#22596, this package only):** every `src/` file reaches 95% of lines and branches, and `BUILD` enforces it per file (`tests/coverage_gate.mjs`).
- **Source list (#22637 item 1):** `BUILD` and `BUILD_windows` run `check_source_list.py`; the redundant `"include": []` is removed from `tsconfig.json`, which the check does not allow.
- Fixed: a failing matcher could throw `TypeError` while describing a value whose `toString` throws.

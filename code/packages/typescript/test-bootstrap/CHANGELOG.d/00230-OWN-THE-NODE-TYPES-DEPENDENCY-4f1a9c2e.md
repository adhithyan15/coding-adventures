### Own `@types/node` directly

- `package.json` declares the devDependency `@types/node` `^22.20.1`, locked at 22.20.1. `src/sabotage.ts` imports `node:async_hooks`, and the repo-wide TypeScript portability contract requires a package that uses a Node builtin to own its types. The name is already in the npm dependency inventory, and there are still no runtime dependencies.

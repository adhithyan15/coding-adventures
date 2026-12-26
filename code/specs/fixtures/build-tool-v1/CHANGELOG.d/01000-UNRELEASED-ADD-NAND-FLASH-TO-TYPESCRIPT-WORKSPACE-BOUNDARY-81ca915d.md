## Unreleased - Add nand-flash to TypeScript workspace boundary

- Add `code/packages/typescript/nand-flash` to `typescript-workspace-configuration` because its package `tsconfig.json` extends the shared base. The boundary has 27 entries, 42 input registrations, 513 scopes, and 534 authorizations (digest `cb6fb486...`); all `boundary_sha256` pins in the corpus and Go/Python digest assertions were refreshed.


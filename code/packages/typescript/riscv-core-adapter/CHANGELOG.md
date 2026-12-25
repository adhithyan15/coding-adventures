# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage`; line threshold stays 80%). Test count unchanged (4).
- `expect.arrayContaining([expect.objectContaining(...)])` is replaced by a local `expectContainsObjects` helper (`tests/contains-objects.ts`).
- The two external fixture adapters (`code/specs/fixtures/{go-riscv-d05-v1,rv32i-topology-v1}/test-adapters/typescript/adapter.test.ts`) now import `describe`/`expect`/`it` from the built test-bootstrap instead of relying on Vitest globals, and run through the new `test:fixture:d05` and `test:fixture:rv32i` scripts (`node --test`) instead of `npx vitest run --root ... --config vitest.config.ts`. `vitest.config.ts` is deleted; `programs/typescript/unix-history-simulator` BUILD/BUILD_windows were updated to call `npm run test:fixture:d05`.

- Compare the shared bounded RV32I topology input through the real TypeScript
  Core in four-stage and classic five-stage layouts, with sequential state,
  retirement-cycle, and no-data-access assertions in the external test adapter.

## 0.1.0

- Add a bounded real RV32I adapter for the generic TypeScript five-stage Core.
- Compare the canonical D05 input against the independent sequential RISC-V simulator.

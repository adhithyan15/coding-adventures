# host-test-run

Runs some of a fixed set of test files under one fixed runner and returns `{status, tap, lcov}`. It cannot run anything else.

Contract: [`host-test-run.warrant`](host-test-run.warrant). Design: [VER38](../../VER38-host-capabilities-as-warrant-contracts.md).

**Checked today:** the `v1` part of the file (errors, stand-in operations, pure rules).
**Not checked yet:** the `--|` port declaration, which is proposed syntax (VER38 section 3).
No mirror or adapter exists yet.

## Use

```ts
const { status, tap, lcov } = await runner.run(["lz77.test"], 0n, Sabotage.Off);
await runner.run([], 0n, Sabotage.Off);     // throws NO_FILES
```

Test files get an empty environment, interactive runs included, with no way to opt back in (VER38
section 9.4). Only an entry file calls the adapter's `bind`; there is no factory port.

A failing test is a non-zero `status`, not an error. The port narrows the caller only: the test
code has the authority of the process that runs it.

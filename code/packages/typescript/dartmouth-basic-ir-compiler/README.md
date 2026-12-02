# @coding-adventures/dartmouth-basic-ir-compiler

Dartmouth BASIC frontend and runtime built on top of the TypeScript LANG VM (`interpreter-ir`, `vm-core`, `codegen-core`, and `jit-core`).

## Features

- `parseBasicLines(source)` — parses numbered BASIC lines and sorts them in ascending order
- `compileDartmouthBasic(source, moduleName?)` — compiles Dartmouth BASIC statements (`LET`, `PRINT`, `GOTO`, `IF ... THEN`, `FOR ... TO ... STEP`, `NEXT`, `REM`, `END`, `STOP`) to a validated `IirModule`
- `runDartmouthBasic(source, jit?)` — executes compiled BASIC programs via `VMCore` or `JITCore` and captures printed output
- `emitDartmouthBasic(source, target)` — emits backend target artifacts via `BackendRegistry`

## Running Tests

```bash
npm ci
npm run build
npm test
```

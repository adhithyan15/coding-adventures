# busicom-calculator

An interactive simulator of the Busicom 141-PF, the desktop calculator whose
firmware ran on the Intel 4004. You press a key and then follow that keypress
down the stack: ROM instructions, CPU state and ALU work, timing, logic gates,
and finally individual transistors.

## How it fits in the stack

The app is a React + Vite front end over the repository's own gate-level
hardware packages:

| Layer | Package |
|-------|---------|
| Transistors | `@coding-adventures/transistors` |
| Logic gates | `@coding-adventures/logic-gates` |
| Adders / ALU | `@coding-adventures/arithmetic` |
| Clock | `@coding-adventures/clock` |
| 4004 CPU | `@coding-adventures/intel4004-gatelevel` |

`src/cpu/tracing-cpu.ts` wraps the gate-level 4004 and records an execution
trace for each instruction. The views under `src/components/` (calculator,
cpu-view, alu-view, timing-view, gate-view, transistor-view and
execution-flow) render that trace at each level of detail.
`src/rom/` holds the calculator firmware.

## Usage

```bash
npm ci
npm run dev      # Vite dev server
npm run build    # tsc -b && vite build
npm test         # node:test + @coding-adventures/test-bootstrap, 80% line gate on src/**
```

`BUILD` and `BUILD_windows` install test-bootstrap and the local hardware
packages first, then run the tests and the production build. CI uses them.

## Tests

The tests live in `tests/` and cover the ROM, ROM debugging and the tracing
CPU. They are pure logic, so they need no DOM. Keeping them out of `src/`
means the app's `tsc -b` and the Pages build never type-check test-only
imports.

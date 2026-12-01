# Unix History Simulator (browser)

Live: <https://adhithyan15.github.io/coding-adventures/unix-history/>

An original browser workbench for a First Edition Unix-inspired file read, two
synthetic OS policies, and a bounded RV32I machine on synthetic boards. See
[HOS00](../../../specs/HOS00-historical-os-simulator.md) and
[HOS03b2](../../../specs/HOS03b2-browser-workbench.md) for the scope and
fidelity boundaries.

The CPU panel keeps its synthetic-board instruction mode as the default and
offers an optional live RV32I Core-cycle mode for the bounded D05 program. The
latter advances the actual TypeScript five-stage Core one cycle at a time and
shows its stage tokens, next-fetch PC, WB retirements, stalls, flushes, and
operand bypasses. Its timing is the TypeScript Core's own; it is not a Go
pipeline replay or a claim of historical cycle fidelity. See
[HOS07b1](../../../specs/HOS07b1-browser-live-core-cycle-view.md) and
[HOS07b](../../../specs/HOS07b-typescript-rv32i-staged-adapter.md).

With Node.js 22.23.5 or newer:

```sh
npm ci
npm run dev
```

Open the URL printed by Vite. In the Unix panel, **Step** executes one modeled
syscall and **Run** completes the loaded command. Load `cat /hello`, `cat
/empty` or `ls /etc` to compare successful reads, immediate EOF and directory
lookup. The OS profile panel advances one logical transition at a time. In
board instruction mode, the CPU advances one RV32I instruction through the
existing board bus. In Core-cycle mode, Step advances one actual Core cycle and
Run continues until halt or the input's 100-cycle bound. Each panel and CPU
mode owns separate in-memory state and counters. `npm run build` builds static
files into `dist/`.

This program renders the console, syscall trace and open descriptors, plus the
live profile state/effects, board CPU registers/device effects, and optional
Core stage/retirement trace. The reusable
Unix simulator lives in the [TypeScript library](../../../packages/typescript/unix-history-simulator);
the reusable OS and machine components live in the
[architecture library](../../../packages/typescript/os-architecture-simulator).
Run `npm test` to test the browser controls in a DOM environment.

## Deployment

`.github/workflows/deploy-unix-history.yml` builds, tests and publishes the app
to GitHub Pages under `unix-history/` on every push to `main` that touches the
app, its package chain or the `code/specs/fixtures` it inlines. Pull requests
build and test only. `vite.config.ts` sets `base: "./"` so every asset URL is
relative, and `npm run check:dist` (`scripts/check-dist-relocatable.mjs`) fails
if the built `dist/` contains a root-absolute or missing asset URL.

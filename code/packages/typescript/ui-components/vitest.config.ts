import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "jsdom",
    // Vitest's jsdom default is runScripts: "dangerously", which runs markup
    // scripts and on* handlers inside the test page. jsdom is no sandbox.
    // "outside-only" keeps the DOM and leaves markup inert. Passing
    // undefined would fall back to vitest's default.
    environmentOptions: { jsdom: { runScripts: "outside-only" } },
    globals: true,
    // Vitest's 5 s / 10 s defaults assume the suite owns the machine. On
    // main's sharded full build ~970 packages test on one runner, and a
    // stalled worker failed trivial synchronous tests here after 5-18 s of
    // wall clock (ci.yml run 38509620113). 30 s keeps an order of magnitude
    // of headroom; nothing in this suite does network I/O that a bigger
    // budget could hide. See
    // lessons.d/vitest-s-default-timeouts-are-too-tight-for-a-suite-that-shares.md
    testTimeout: 30000,
    hookTimeout: 30000,
  },
});

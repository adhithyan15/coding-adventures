import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // Why these timeouts are not vitest's 5 s / 10 s defaults.
    //
    // Every case here does real filesystem work: it builds a temporary site,
    // stages a tree, takes a lock, renames directories and cleans up. On a
    // Windows runner that is also compiling Rust, NTFS metadata calls slow
    // down a great deal. "publishes changed bytes even when the old file has
    // the same size" took 5,234 ms and then 5,232 ms on two separate
    // `build (windows-2025)` jobs, a few milliseconds over the 5,000 ms
    // default, while the same case runs in well under a second on Linux.
    // Neighbouring cases ran at 4,004 ms and 2,279 ms in the same job.
    //
    // 30 s keeps an order of magnitude of headroom. The suite does no network
    // I/O, so a bigger budget hides no hang: a stuck case still fails, just
    // later. The assertions are unchanged. See
    // lessons.d/vitest-s-default-timeouts-are-too-tight-for-a-suite-that-shares.md
    testTimeout: 30000,
    hookTimeout: 30000,
    coverage: {
      provider: "v8",
      reporter: ["text", "lcov"],
      include: ["src/**/*.ts"],
    },
  },
});

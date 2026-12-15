- The build script now runs Forme with an explicit 4 GiB V8 heap
  (`node --max-old-space-size=4096 …/forme-cli/bin/forme.mjs build`). The
  in-process build of about 2,200 pages already peaked near 2.5 GB resident on
  Linux, and on the macOS runner V8's default old-space limit (about 2 GiB) is
  below that. Design pass B added about 85 MB and the macOS build ran out of
  heap. The limit is explicit now, so the build no longer depends on each
  platform's default. Calling `node` directly also works on Windows, where an
  inline `NODE_OPTIONS=` prefix would not. The reproducible-build test
  (`product-build.test.ts`) and `stress.ts` start their own Forme builds with
  `process.execPath`. They now pass the same `--max-old-space-size=4096`, because
  they too ran out of heap on macOS once the main build was fixed.

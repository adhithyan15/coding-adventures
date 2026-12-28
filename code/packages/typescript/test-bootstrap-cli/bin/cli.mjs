#!/usr/bin/env node
// The entry of `test-bootstrap`.  The wiring is in src/cli.host.ts.  The status
// is assigned, not passed to `process.exit`, so that piped output is not cut.
import "./resolve-ts.mjs";
import process from "node:process";

const { main, runEntry } = await import("../dist/cli.host.js");
await runEntry(process, main);

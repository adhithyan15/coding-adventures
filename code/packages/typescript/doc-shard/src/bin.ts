#!/usr/bin/env node
// npm may launch through a symlink or a platform-specific shim. A dedicated
// entry point runs main without comparing that launcher path to a module URL.
import { main } from "./cli.js";

process.exitCode = main();

/**
 * Command-line entry point: the application boundary that owns standard output.
 *
 * `index.ts` stays a pure library (it only returns data and strings); this file
 * is the single place that writes to the console, so reusable code never talks
 * to the host's standard streams directly.
 */
import {
  formatLinearFailure,
  formatTrace,
  formatXorRun,
  runLinearFailureDemo,
  runXorDemo,
} from "./index.js";

const linear = runLinearFailureDemo();
const hidden = runXorDemo();
console.log(formatLinearFailure(linear));
console.log("");
console.log("With one hidden layer:");
console.log(formatXorRun(hidden));
console.log("");
console.log(formatTrace(hidden.trace));

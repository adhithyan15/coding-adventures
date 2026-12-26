/**
 * load-package.mjs — load the whole kit before any test runs.
 *
 * Node's coverage report lists only the files that were actually loaded. A
 * source module that no test imports would not show up as 0% covered; it would
 * simply be missing, and the gate would pass without it. Importing the entry
 * point pulls in every module the kit exports, so an untested one is counted
 * against the threshold instead of silently ignored.
 */
import "../src/index.js";

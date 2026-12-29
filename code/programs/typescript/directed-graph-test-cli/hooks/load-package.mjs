/**
 * load-package.mjs — load the whole package under test before any test runs.
 *
 * Node's coverage report lists only the files that were actually loaded. A
 * source module that no test imports would not show up as 0% covered; it would
 * simply be missing, and the gate would pass without it. Importing the public
 * entry point pulls in every module the package exports, so an untested one is
 * counted against the threshold instead of silently ignored.
 */
import "../../../../packages/typescript/directed-graph/src/index.js";

/**
 * The public test-definition API bound to node's runner: the only file that
 * imports `node:test`.  The package's `./runner` subpath and `index.ts` both
 * serve this file, so `import { it } from "@coding-adventures/test-bootstrap"`
 * works as before.
 *
 * hand-written bridge; to be generated from Warrant capability contracts.
 */
import nodeTest from "node:test";
import { createRunner, type TestHost } from "./runner.js";

export * from "./runner.js";

export const { describe, it, test, beforeEach, afterEach, before, after } = createRunner(
  nodeTest as unknown as TestHost,
);
export const beforeAll = before;
export const afterAll = after;

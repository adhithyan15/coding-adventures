/**
 * A test file that passes every assertion it makes, while one of its listeners
 * throws. `events-security.test.ts` runs it in a child process: it must fail.
 */
import { it } from "node:test";
import { env } from "../support.js";

it("dispatches to a listener that throws", () => {
  const { document, Event } = env();
  document.body!.addEventListener("go", () => {
    throw new Error("thrown by the listener");
  });
  document.body!.dispatchEvent(new Event("go"));
});

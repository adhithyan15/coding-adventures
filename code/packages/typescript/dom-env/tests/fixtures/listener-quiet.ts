/** The control for `listener-throws.ts`: the same file, with nothing thrown. */
import { it } from "node:test";
import { env } from "../support.js";

it("dispatches to a listener that returns", () => {
  const { document, Event } = env();
  document.body!.addEventListener("go", () => {});
  document.body!.dispatchEvent(new Event("go"));
});

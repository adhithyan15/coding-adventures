import { throws } from "node:assert/strict";
import { it } from "node:test";
import "../dist/never-pass.js";
import { expect } from "../dist/matchers.js";
import { armSabotage, NEVER_PASS_MESSAGE, type SabotageMode } from "../dist/sabotage.js";

it("the preload fixes never-pass before assertions run", async () => {
  throws(() => armSabotage("unknown" as SabotageMode), {
    message: "armSabotage: the mode is none or never-pass",
  });
  throws(() => armSabotage("none"), { message: "armSabotage: the sabotage mode is already fixed" });

  await Promise.resolve();
  throws(() => expect(1).toBe(1), { message: NEVER_PASS_MESSAGE });
});

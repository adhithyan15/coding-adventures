import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

// A timer left by one test must not be credited to the next one.
it("leaves a timer", () => { setTimeout(() => swallow(() => checkProperty(yes)), 20); });
it("next", async () => { await sleep(60); });

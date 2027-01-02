import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

it("times out", { timeout: 30 }, async () => { await sleep(80); swallow(() => checkProperty(yes)); });
it("after timeout", async () => { await sleep(120); });

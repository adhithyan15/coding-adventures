import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

// The second layer: overlap that did not come through the refusing wrapper.
import { describe as rawDescribe } from "node:test";
rawDescribe("conc", { concurrency: true }, () => {
  it("a", async () => { await sleep(40); });
  it("b", async () => { await sleep(10); });
});

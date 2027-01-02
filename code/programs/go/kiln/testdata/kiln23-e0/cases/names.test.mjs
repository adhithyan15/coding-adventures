import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

describe("s", () => {
  describe("inner", () => { it("q > r", async () => { await null; checkProperty(yes); }); });
  test("sync", () => { checkProperty(yes); });
});
it("done style", (t, done) => { setImmediate(() => { checkProperty(yes); done(); }); });
it("after awaits and timers", async () => { await sleep(5); await Promise.all([sleep(1).then(() => checkProperty(yes))]); });

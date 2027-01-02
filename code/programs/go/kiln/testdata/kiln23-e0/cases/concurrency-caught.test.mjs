import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

swallow(() => describe("a", { concurrency: true }, () => {}));
swallow(() => it("b", { concurrency: 2 }, () => {}));
swallow(() => test("c", { concurrency: true }, () => {}));
it("p", () => {});

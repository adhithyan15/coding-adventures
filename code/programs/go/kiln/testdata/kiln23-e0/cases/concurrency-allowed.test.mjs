import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

describe("a", { concurrency: 1 }, () => { it("p", () => { checkProperty(yes); }); });
describe("b", { concurrency: false }, () => { it("q", () => { checkProperty(yes); }); });

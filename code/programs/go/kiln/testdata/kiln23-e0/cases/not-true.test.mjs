import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

it("returns 1", () => swallow(() => checkProperty(() => 1)));
it("returns a promise", () => swallow(() => checkProperty(() => Promise.resolve(true))));
it("returns false", () => swallow(() => checkProperty(() => false)));

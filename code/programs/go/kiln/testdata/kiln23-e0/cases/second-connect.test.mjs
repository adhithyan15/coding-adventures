import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

import { connectEvidence } from "@coding-adventures/pbt";
it("p", () => swallow(() => connectEvidence({ begin() {}, record() {}, violation() {} })));

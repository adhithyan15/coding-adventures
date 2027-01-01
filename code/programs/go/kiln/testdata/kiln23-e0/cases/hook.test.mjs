import { describe, it, test } from "@coding-adventures/test-bootstrap";
import { checkProperty } from "@coding-adventures/pbt";
const yes = () => true;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const swallow = (f) => { try { f(); } catch {} };

import { beforeEach } from "node:test";
beforeEach(() => swallow(() => checkProperty(yes)));
it("p", () => {});

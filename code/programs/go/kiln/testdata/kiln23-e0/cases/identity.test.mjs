// One campaign per engine, and what this process resolved each engine to.
import { appendFileSync } from "node:fs";
import * as pbt from "@coding-adventures/pbt";
import * as fuzz from "@coding-adventures/fuzz";
import * as bootstrap from "@coding-adventures/test-bootstrap";

appendFileSync(process.env.KILN23_PROBE_LOG, JSON.stringify({
  where: "test",
  pid: process.pid,
  connected: { pbt: pbt.connected(), fuzz: fuzz.connected(), "test-bootstrap": bootstrap.connected() },
  engines: Object.fromEntries(["pbt", "fuzz", "test-bootstrap"].map((n) => [n, import.meta.resolve(`@coding-adventures/${n}`)])),
}) + "\n");

bootstrap.describe("s", () => {
  bootstrap.it("p", () => {
    pbt.checkProperty(() => true);
    fuzz.fuzzTarget(() => {});
  });
});

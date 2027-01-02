import { appendFileSync } from "node:fs";
import { it } from "node:test";

appendFileSync(process.env.KILN23_PROBE_LOG, JSON.stringify({ where: "testfile", pid: process.pid, dirSeen: process.env.KILN_EVIDENCE_DIR !== undefined }) + "\n");
it("b", () => {});

// Which processes run the preload: a test file that also starts a grandchild.
import { appendFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { it } from "node:test";

appendFileSync(process.env.KILN23_PROBE_LOG, JSON.stringify({ where: "testfile", pid: process.pid, dirSeen: process.env.KILN_EVIDENCE_DIR !== undefined }) + "\n");
it("grandchild", () => {
  const program = "require('fs').appendFileSync(process.env.KILN23_PROBE_LOG, JSON.stringify({where:'grandchild',pid:process.pid,context:process.env.NODE_TEST_CONTEXT??null})+'\\n')";
  spawnSync(process.execPath, ["-e", program]);
});

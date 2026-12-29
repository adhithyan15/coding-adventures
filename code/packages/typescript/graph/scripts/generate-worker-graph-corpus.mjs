/** Replayable bytes, not random OS entropy, for the worker graph model gate. */
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const output = fileURLToPath(new URL("../verification/worker-graph-corpus.txt", import.meta.url));
const lines = [];
for (let seed = 1; seed <= 256; seed++) {
  let state = Math.imul(seed, 0x9e3779b1) >>> 0;
  const bytes = [];
  for (let index = 0; index < 64; index++) {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    bytes.push(state & 255);
  }
  lines.push(Buffer.from(bytes).toString("hex"));
}
const expected = `${lines.join("\n")}\n`;
if (process.argv[2] === "--write") {
  writeFileSync(output, expected);
} else if (process.argv[2] === "--check") {
  if (readFileSync(output, "utf8") !== expected) throw new Error("worker graph corpus drift");
  console.log("worker graph corpus: 256 deterministic 64-byte histories PASS");
} else {
  throw new Error("usage: generate-worker-graph-corpus.mjs --write|--check");
}

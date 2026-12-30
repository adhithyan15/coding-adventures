// KILN23 E0 spike: the stand-in for typescript/kiln-evidence's preload
// (KILN23 section 3.2).  The harness copies this file into the staged tree and
// names it with `node --import file:///...`.  It is a visible entry-point
// dependency on a command line, not an injection into another program.
//
// What it does, in order:
//   1. decide whether to connect at all (the three refusals below);
//   2. read the built-in `fullName` getter once, before any test module loads;
//   3. create its own evidence file, then connect both engines and the runner.
//
// It changes nothing it does not own: it reads a getter, it never redefines it,
// and every seam it uses is one the stand-in packages export for it.
import { appendFileSync, openSync, writeSync } from "node:fs";
import { isAbsolute } from "node:path";
import { AsyncLocalStorage } from "node:async_hooks";
import * as nodeTest from "node:test";
import * as pbt from "@coding-adventures/pbt";
import * as fuzz from "@coding-adventures/fuzz";
import * as bootstrap from "@coding-adventures/test-bootstrap";

const probeLog = process.env.KILN23_PROBE_LOG;
const probe = (o) => {
  if (probeLog) appendFileSync(probeLog, JSON.stringify({ where: "preload", pid: process.pid, ...o }) + "\n");
};

// `--preserve_symlinks` is accepted by node too, so compare with dashes only.
const flag = (text) => text.replaceAll("_", "-").startsWith("--preserve-symlinks");
const preserves = () =>
  process.execArgv.some(flag) ||
  (process.env.NODE_OPTIONS ?? "").split(/\s+/).some(flag) ||
  process.env.NODE_PRESERVE_SYMLINKS !== undefined ||
  process.env.NODE_PRESERVE_SYMLINKS_MAIN !== undefined;

// The harness's control run asks to skip the symlink refusal, to show what the
// refusal prevents.  A real preload has no such switch.
const allowPreserve = new URL(import.meta.url).searchParams.has("allow-preserve");

const dir = process.env.KILN_EVIDENCE_DIR;
const refusal =
  process.env.NODE_TEST_CONTEXT === undefined ? "no-node-test-context"
  : preserves() && !allowPreserve ? "preserve-symlinks"
  : dir === undefined || !isAbsolute(dir) ? "no-absolute-evidence-dir"
  : undefined;

probe({
  ppid: process.ppid,
  context: process.env.NODE_TEST_CONTEXT ?? null,
  dirSeen: dir !== undefined,
  refused: refusal ?? null,
  url: import.meta.url,
  engines: Object.fromEntries(["pbt", "fuzz", "test-bootstrap"].map((n) => [n, import.meta.resolve(`@coding-adventures/${n}`)])),
});

if (refusal === undefined) connect();

function connect() {
  // Node exports no TestContext, so its prototype comes from the context of a
  // root `before` hook registered here (KILN23 section 3.1).
  let prototype;
  nodeTest.before((context) => { prototype = Object.getPrototypeOf(context); });
  const ranAtRegistration = prototype !== undefined;
  probe({ rootBeforeRanAtRegistration: ranAtRegistration });
  if (!ranAtRegistration) return;
  const fullName = Object.getOwnPropertyDescriptor(prototype, "fullName")?.get;
  probe({ capturedFullNameGetter: fullName !== undefined });
  if (fullName === undefined) return;

  const fd = openSync(`${dir}/${process.pid}.jsonl`, "wx", 0o600);
  const write = writeSync;
  const line = (o) => write(fd, JSON.stringify({ schema: "kiln-evidence/2", ...o }) + "\n");
  const violation = (kind) => line({ violation: kind });

  const origin = new AsyncLocalStorage(); // which test started this async work
  let current; // the test whose body is running

  // The test this piece of async work belongs to, only if it is running now.
  const running = () => {
    const test = origin.getStore();
    return test !== undefined && test === current ? test : undefined;
  };

  bootstrap.connectCurrentTest({
    violation,
    run(context, invoke, callbackStyle) {
      if (current !== undefined) violation("concurrent-test");
      const test = { name: Reflect.apply(fullName, context, []), begun: new Set() };
      probe({ samePrototype: Object.getPrototypeOf(context) === prototype });
      current = test;
      const finish = () => { if (current === test) current = undefined; };
      let result;
      try {
        result = origin.run(test, () => invoke(finish));
      } catch (error) {
        finish();
        throw error;
      }
      if (callbackStyle) return result; // `finish` runs when `done` is called
      if (typeof result?.then === "function") return result.then(
        (value) => { finish(); return value; },
        (error) => { finish(); throw error; },
      );
      finish();
      return result;
    },
  });

  const sink = {
    begin(engine) {
      const test = running();
      const kind = test === undefined ? "outside-test" : test.begun.has(engine) ? "second-campaign" : undefined;
      if (kind !== undefined) {
        violation(kind);
        throw new Error(`kiln-evidence: ${kind}`);
      }
      test.begun.add(engine);
    },
    record({ engine, ...counts }) {
      const test = running();
      if (test === undefined) return void violation("outside-test");
      line({ engine, test: test.name, ...counts });
    },
    violation,
  };
  pbt.connectEvidence(sink);
  fuzz.connectEvidence(sink);
}

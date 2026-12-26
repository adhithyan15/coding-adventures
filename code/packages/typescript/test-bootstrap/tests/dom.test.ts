/**
 * `--dom` (BR05 §7). The refusals are plain functions, tried with fakes. The
 * preload is run for real, through the CLI, against the sibling `dom-env`,
 * which BUILD builds first.
 */
import { describe, it } from "node:test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { expect } from "../dist/matchers.js";
import { refuseExistingDom, refuseSharedRealm, requireDomEnvDependency, valuesOf } from "../dist/dom-realm.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CLI = path.join(HERE, "..", "bin", "cli.mjs");
const DOM_ENV = path.join(HERE, "..", "..", "dom-env");

describe("the preload's refusals", () => {
  it("refuses one process for many test files, however it is asked", () => {
    for (const argv of [
      ["--test-isolation=none"],
      ["--experimental-test-isolation=none"],
      ["--test", "--test-isolation", "none"],
      ["--experimental-test-isolation", "none"],
    ]) {
      expect(() => refuseSharedRealm(argv)).toThrow("isolation");
    }
    refuseSharedRealm(["--test", "--test-isolation=process", "none", "--test-isolation"]);
  });

  it("refuses a realm that has a DOM", () => {
    expect(() => refuseExistingDom({ window: undefined })).toThrow("already defined");
    expect(() => refuseExistingDom({ document: 1 })).toThrow("already defined");
    refuseExistingDom({});
  });

  it("takes dom-env only from a file: dependency on the sibling", () => {
    const check = (manifest: unknown): void =>
      requireDomEnvDependency(JSON.stringify(manifest), "/repo/dom-env", (spec) => path.posix.resolve("/repo/app", spec));
    const name = "@coding-adventures/dom-env";
    check({ dependencies: { [name]: "file:../dom-env" } });
    check({ devDependencies: { [name]: "file:/repo/dom-env/" } });
    for (const bad of [
      null,
      {},
      { dependencies: null },
      { dependencies: { [name]: "^0.1.0" } },
      { dependencies: { [name]: 1 } },
      { dependencies: { [name]: "file:../../elsewhere/dom-env" } },
      { peerDependencies: { [name]: "file:../dom-env" } },
      Object.create({ dependencies: { [name]: "file:../dom-env" } }),
    ]) {
      expect(() => check(bad)).toThrow("must depend on");
    }
  });

  it("takes exactly the names listed, as plain values", () => {
    expect(valuesOf({ a: 1, b: 2, c: 3 }, ["a", "b"], ["c"])).toEqual([["a", 1], ["b", 2]]);
    expect(() => valuesOf({ a: 1, extra: 2 }, ["a"], [])).toThrow("does not list");
    expect(() => valuesOf({ a: 1, [Symbol("s")]: 2 }, ["a"], [])).toThrow("does not list");
    expect(() => valuesOf({}, ["a"], [])).toThrow("no plain value for a");
    let ran = false;
    const trap = { get a(): number { ran = true; return 1; } };
    expect(() => valuesOf(trap, ["a"], [])).toThrow("no plain value for a");
    expect(ran).toBe(false);
  });
});

/** What one test file sees under `--dom`. */
const SUBJECT = `
import { test } from "node:test";
import assert from "node:assert";

test("the realm", async () => {
  assert.ok(window === globalThis && self === globalThis);
  assert.strictEqual(window.document, document);
  assert.strictEqual(document.defaultView, window);
  assert.strictEqual(location.href, "http://localhost/");
  for (const name of ["window", "document", "Event", "navigator", "FormData"]) {
    const d = Object.getOwnPropertyDescriptor(globalThis, name);
    assert.deepStrictEqual([d.writable, d.configurable], [false, false], name);
  }
  // Asked through Reflect, which answers false where an assignment would throw.
  assert.strictEqual(Reflect.set(globalThis, "document", 1), false);
  assert.strictEqual(Reflect.defineProperty(globalThis, "matchMedia", { value: 1 }), false);
  assert.strictEqual(Reflect.defineProperty(navigator, "clipboard", { value: 1 }), false);

  let seen = 0;
  new MutationObserver((records) => { seen = records.length; }).observe(document.body, { childList: true });
  document.body.appendChild(document.createElement("p"));
  await new Promise((done) => setTimeout(done, 0));
  assert.strictEqual(seen, 1);
  const time = await new Promise((done) => requestAnimationFrame(done));
  assert.strictEqual(typeof time, "number");
  cancelAnimationFrame(requestAnimationFrame(() => assert.fail("withdrawn")));
  await new Promise((done) => setTimeout(done, 40));

  // A form is read into Node's own FormData, so Node can send it.
  const form = document.body.appendChild(document.createElement("form"));
  form.innerHTML = '<input name="user" value="ada"><button name="go" value="1">go</button>';
  const data = new FormData(form, form.querySelector("button"));
  const sent = new Response(data);
  assert.match(sent.headers.get("content-type"), /^multipart\\/form-data; boundary=/);
  const back = await sent.formData();
  assert.deepStrictEqual([...back], [["user", "ada"], ["go", "1"]]);
  assert.ok(back instanceof FormData && data instanceof FormData);
  assert.strictEqual(new URLSearchParams(new FormData(form)).toString(), "user=ada");

  const target = new EventTarget();
  let heard = 0;
  target.addEventListener("x", () => heard++);
  target.dispatchEvent(new Event("x"));
  assert.strictEqual(heard, 1);

  // Node's own parts still work beside the replaced names (BR05 §7.3).
  assert.strictEqual(await (await fetch("data:text/plain,hi")).text(), "hi");
  const abort = new AbortController();
  let aborted = false;
  abort.signal.addEventListener("abort", () => { aborted = true; });
  abort.abort();
  assert.ok(aborted);
});
`;

function run(manifest: object, env: Record<string, string> = {}, flags = ["--dom"]): { status: number | null; out: string } {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dom-preload-"));
  try {
    fs.writeFileSync(path.join(dir, "package.json"), JSON.stringify(manifest));
    fs.writeFileSync(path.join(dir, "subject.test.mjs"), SUBJECT);
    const clean: NodeJS.ProcessEnv = { ...process.env, ...env };
    delete clean.NODE_TEST_CONTEXT;
    const child = spawnSync(process.execPath, [CLI, ...flags, "subject.test.mjs"], {
      cwd: dir,
      env: clean,
      encoding: "utf-8",
      timeout: 60_000,
    });
    return { status: child.status, out: child.stdout + child.stderr };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

const GOOD = { devDependencies: { "@coding-adventures/dom-env": `file:${DOM_ENV}` } };

describe("test-bootstrap --dom", () => {
  it("furnishes each test file's realm", () => {
    const { status, out } = run(GOOD);
    expect([status, /# pass 1\b/.test(out) ? "passed" : out]).toEqual([0, "passed"]);
  });

  it("stops without the dependency", () => {
    const { status, out } = run({});
    expect([status === 0, out.includes("must depend on")]).toEqual([false, true]);
  });

  it("stops if something defined a window first", () => {
    const { status, out } = run(GOOD, { NODE_OPTIONS: "--import data:text/javascript,Reflect.set(globalThis,%22window%22,1)" });
    expect([status === 0, out.includes("already defined")]).toEqual([false, true]);
  });

  it("is refused without test files", () => {
    const child = spawnSync(process.execPath, [CLI, "--dom"], { encoding: "utf-8" });
    expect(child.status === 0).toBe(false);
    expect(child.stderr.includes("--dom applies to test files")).toBe(true);
  });
});

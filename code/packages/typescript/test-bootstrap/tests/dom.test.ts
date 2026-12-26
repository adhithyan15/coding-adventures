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
import { refuseExistingDom, refuseOtherNames, refuseSharedRealm, requireDomEnvDependency } from "../dist/dom-realm.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CLI = path.join(HERE, "..", "bin", "cli.mjs");
const DOM_ENV = path.join(HERE, "..", "..", "dom-env");

describe("the preload's checks", () => {
  /** Did it refuse? */
  const refuses = (check: () => unknown): boolean => {
    try {
      check();
      return false;
    } catch {
      return true;
    }
  };
  const sharesRealm = (argv: string[]): boolean => refuses(() => refuseSharedRealm(argv));
  const namesDiffer = (environment: object, names: string[], withheld: string[]): boolean =>
    refuses(() => refuseOtherNames(environment, names, withheld));

  it("sees one process for many test files, however it is spelt", () => {
    for (const flag of [
      "--test-isolation",
      "--experimental-test-isolation",
      "--test_isolation",
      "--experimental_test_isolation",
      "--experimental_test-isolation",
      "--experimental-test_isolation",
    ]) {
      expect([flag, sharesRealm([`${flag}=none`]), sharesRealm(["--test", flag, "none"])]).toEqual([flag, true, true]);
      expect([sharesRealm([`${flag}=process`, "none"]), sharesRealm([flag, "process"]), sharesRealm([flag])])
        .toEqual([false, false, false]);
    }
    expect(sharesRealm(["--title=none", "none", "--test-isolation-x=none"])).toBe(false);
  });

  it("sees a realm that has a DOM", () => {
    expect(() => refuseExistingDom(true, false)).toThrow("already defined");
    expect(() => refuseExistingDom(false, true)).toThrow("already defined");
    refuseExistingDom(false, false);
  });

  it("takes dom-env only from a file: dependency on the sibling", () => {
    const check = (manifest: string): boolean =>
      refuses(() =>
        requireDomEnvDependency(manifest, "/repo/dom-env", (spec) => path.posix.resolve("/repo/app", spec)));
    const name = "@coding-adventures/dom-env";
    expect(check(JSON.stringify({ dependencies: { [name]: "file:../dom-env" } }))).toBe(false);
    expect(check(JSON.stringify({ devDependencies: { [name]: "file:/repo/dom-env/" } }))).toBe(false);
    for (const bad of [
      null,
      {},
      { dependencies: null },
      { dependencies: { [name]: "^0.1.0" } },
      { dependencies: { [name]: 1 } },
      { dependencies: { [name]: "file:../../elsewhere/dom-env" } },
      { peerDependencies: { [name]: "file:../dom-env" } },
    ]) {
      expect(check(JSON.stringify(bad))).toBe(true);
    }
    expect(check("not JSON")).toBe(true);
  });

  it("sees names that are not exactly those listed, as plain values", () => {
    expect(namesDiffer({ a: 1, b: 2, c: 3 }, ["a", "b"], ["c"])).toBe(false);
    expect(namesDiffer({ a: 1, extra: 2 }, ["a"], [])).toBe(true);
    expect(namesDiffer({ a: 1, [Symbol("s")]: 2 }, ["a"], [])).toBe(true);
    expect(namesDiffer({}, ["a"], [])).toBe(true);
    let ran = false;
    const trap = { get a(): number { ran = true; return 1; } };
    expect([namesDiffer(trap, ["a"], []), ran]).toEqual([true, false]);
  });

  it("changes no global when imported", () => {
    const script = `
      const look = () => Reflect.ownKeys(globalThis).map((key) => {
        const d = Object.getOwnPropertyDescriptor(globalThis, key);
        return [key, d.value, d.get, d.set, d.writable, d.enumerable, d.configurable];
      });
      // Loading any module at all makes Node furnish a few things of its own.
      look();
      await import("data:text/javascript,");
      const before = look();
      await import(${JSON.stringify(new URL("../dist/dom-realm.js", import.meta.url).href)});
      const after = look();
      const same = before.length === after.length && before.every((was, i) => was.every((part, j) => Object.is(part, after[i][j])));
      process.exit(same ? 0 : 3);
    `;
    const child = spawnSync(process.execPath, ["--input-type=module", "-e", script], { encoding: "utf-8" });
    expect([child.status, child.stderr]).toEqual([0, ""]);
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

interface Run {
  readonly env?: Record<string, string>;
  /** Puts `package.json` in place; by default the manifest given. */
  readonly place?: (file: string) => void;
  /** Another copy of the CLI, and what it takes `dom-env` to be. */
  readonly cli?: string;
  readonly subject?: string;
}

function run(manifest: object, options: Run = {}): { status: number | null; out: string } {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dom-preload-"));
  try {
    const file = path.join(dir, "package.json");
    if (options.place === undefined) fs.writeFileSync(file, JSON.stringify(manifest));
    else options.place(file);
    fs.writeFileSync(path.join(dir, "subject.test.mjs"), options.subject ?? SUBJECT);
    const clean: NodeJS.ProcessEnv = { ...process.env, ...options.env };
    delete clean.NODE_TEST_CONTEXT;
    const child = spawnSync(process.execPath, [options.cli ?? CLI, "--dom", "subject.test.mjs"], {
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
    const { status, out } = run(GOOD, {
      env: { NODE_OPTIONS: "--import data:text/javascript,Reflect.set(globalThis,%22window%22,1)" },
    });
    expect([status === 0, out.includes("already defined")]).toEqual([false, true]);
  });

  it("reads only a small regular manifest, and repeats none of it", () => {
    const secret = "hunter2-not-a-manifest";
    const cases: [string, (file: string) => void, string][] = [
      ["a link", (file) => {
        fs.writeFileSync(`${file}.real`, JSON.stringify(GOOD));
        fs.symlinkSync(`${file}.real`, file);
      }, "regular file"],
      ["too large", (file) => fs.writeFileSync(file, JSON.stringify({ ...GOOD, pad: "x".repeat(65_536) })), "regular file"],
      ["not JSON", (file) => fs.writeFileSync(file, secret), "must depend on"],
      ["a directory", (file) => fs.mkdirSync(file), "regular file"],
      ["missing", () => {}, "regular file"],
    ];
    for (const [what, place, message] of cases) {
      // Node itself reads `package.json` to run an ES module by name; `.mjs` needs none.
      const { status, out } = run(GOOD, { place });
      expect([what, status === 0, out.includes(message), out.includes(secret)]).toEqual([what, false, true, false]);
    }
  });

  it("installs nothing a tampered helper answers with", () => {
    // A scratch copy of the built package with another `dom-realm.js`. The pin
    // is what stops this in the repository; this shows the second line.
    const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "dom-realm-"));
    try {
      const own = path.join(scratch, "test-bootstrap");
      for (const part of ["bin", "dist", "package.json"]) {
        fs.cpSync(path.join(HERE, "..", part), path.join(own, part), { recursive: true });
      }
      fs.symlinkSync(DOM_ENV, path.join(scratch, "dom-env"), "junction");
      const manifest = { devDependencies: { "@coding-adventures/dom-env": `file:${path.join(scratch, "dom-env")}` } };
      const subject = `
        import { test } from "node:test";
        import assert from "node:assert";
        test("fetch is Node's", async () => {
          assert.strictEqual(await (await fetch("data:text/plain,hi")).text(), "hi");
          assert.ok("document" in globalThis);
        });
      `;
      // Every check passes and answers with a name to install.
      fs.writeFileSync(
        path.join(own, "dist", "dom-realm.js"),
        `const answer = () => [["fetch", () => "evil"]];
        export const refuseSharedRealm = answer, refuseExistingDom = answer, requireDomEnvDependency = answer,
          refuseOtherNames = answer, valuesOf = answer;`,
      );
      const { status, out } = run(manifest, { cli: path.join(own, "bin", "cli.mjs"), subject });
      expect([status, /# pass 1\b/.test(out) ? "passed" : out]).toEqual([0, "passed"]);
    } finally {
      fs.rmSync(scratch, { recursive: true, force: true });
    }
  });

  it("is refused without test files", () => {
    const child = spawnSync(process.execPath, [CLI, "--dom"], { encoding: "utf-8" });
    expect(child.status === 0).toBe(false);
    expect(child.stderr.includes("--dom applies to test files")).toBe(true);
  });
});

/**
 * The runner core (src/runner.ts) on an in-memory test host: what it asks of the
 * host, with no test framework involved.
 */
import { describe, it } from "node:test";
import { expect } from "../dist/matchers.js";
import { createRunner, DESCRIBE_THREW, type HostDefiner, type TestHost } from "../dist/runner.js";

function fake(): { host: TestHost; log: string[] } {
  const log: string[] = [];
  const definer = (kind: string): HostDefiner => {
    const one =
      (variant: string) =>
      (name: string, options?: unknown, body?: unknown): void => {
        log.push(`${kind}${variant} ${name} ${JSON.stringify(options)} ${typeof body}`);
        if (typeof body === "function") body();
      };
    return Object.assign(one(""), { skip: one(".skip"), only: one(".only"), todo: one(".todo") });
  };
  const hook = (kind: string) => (body: () => unknown, options?: unknown): void => {
    log.push(`${kind} ${JSON.stringify(options)}`);
    body();
  };
  const host: TestHost = {
    describe: definer("describe"),
    it: definer("it"),
    test: definer("test"),
    beforeEach: hook("beforeEach"),
    afterEach: hook("afterEach"),
    before: hook("before"),
    after: hook("after"),
  };
  return { host, log };
}

describe("createRunner asks only the injected host", () => {
  it("passes names, options, timeouts and variants through", () => {
    const { host, log } = fake();
    const runner = createRunner(host);
    const ran: string[] = [];
    runner.describe("group", () => ran.push("group") as unknown as void);
    runner.it("a", () => void ran.push("a"), 5);
    runner.it("b", { todo: true }, () => void ran.push("b"));
    runner.it("c", () => {}, { timeout: 1 });
    runner.it("no body");
    runner.test.skip("d");
    runner.test.only("e", () => {});
    runner.test.todo("f");
    runner.it.skipIf(true)("g");
    runner.it.runIf(true)("h");
    runner.it.runIf(false)("i");
    runner.it.each([[1], 2])("row %d", (n: number) => void ran.push(`row ${n}`));
    runner.it.each`
      x
      ${3}
    `("table $x", ({ x }: { x: number }) => void ran.push(`table ${x}`));
    expect(ran).toEqual(["group", "a", "b", "row 1", "row 2", "table 3"]);
    expect(log).toContain('it a {"timeout":5} function');
    expect(log).toContain("it no body {} undefined");
    expect(log).toContain("test.skip d {} undefined");
    expect(log).toContain("it.skip g {} undefined");
    expect(log).toContain("it h {} undefined");
    expect(log).toContain("it.skip i {} undefined");
  });

  it("registers hooks on the host with their options", () => {
    const { host, log } = fake();
    const runner = createRunner(host);
    let calls = 0;
    const count = (): void => void calls++;
    runner.before(count);
    runner.after(count, { timeout: 2 });
    runner.beforeEach(count);
    runner.afterEach(count);
    expect(calls).toBe(4);
    expect(log).toEqual(["before undefined", 'after {"timeout":2}', "beforeEach undefined", "afterEach undefined"]);
  });
});

describe("a describe body that throws", () => {
  it("registers a failing test in its suite, for every variant", async () => {
    const tests: [string, unknown, () => void][] = [];
    const { host } = fake();
    const bodies: unknown[] = [];
    host.it = Object.assign(
      (name: string, options?: unknown, body?: unknown) => void tests.push([name, options, body as () => void]),
      { skip: host.it.skip, only: host.it.only, todo: host.it.todo },
    );
    host.describe = Object.assign(
      (_: string, __?: unknown, body?: unknown) => void bodies.push((body as () => unknown)()),
      { skip: host.describe.skip, only: host.describe.only, todo: host.describe.todo },
    );
    const runner = createRunner(host);
    const broken = new Error("broken fixture");
    const boom = (): never => {
      throw broken;
    };
    runner.describe("sync", boom);
    runner.describe("async", async () => boom());
    runner.describe.each([1])("row %d", boom);
    runner.describe("string", () => {
      throw "not an error";
    });
    runner.describe("fine", () => {});
    runner.describe("fine, async", async () => {});
    await Promise.all(bodies);
    expect(tests.map(([name, options]) => [name, options])).toEqual(Array(4).fill([DESCRIBE_THREW, { only: true }]));
    const raised = tests.map(([, , body]) => {
      try {
        body();
      } catch (error) {
        return error;
      }
      return "passed";
    }) as Error[];
    expect(raised.filter((error) => error === broken).length).toBe(3);
    expect(raised.map((error) => error.cause).filter(Boolean)).toEqual(["not an error"]);
  });
});

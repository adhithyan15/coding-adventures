/**
 * vite-plugin-lattice.test.ts — Unit tests for the Lattice Vite plugin.
 *
 * Tests the plugin factory function and its basic properties.
 * Transform behavior is tested via the Playwright e2e tests in the
 * todo-app (which exercise the full Vite + plugin pipeline).
 *
 * The transform hook now uses ssrLoadModule (async, requires server),
 * so we test the plugin's configuration and initialization here, not
 * the transpilation itself (which is covered by lattice-transpiler tests).
 */

import { describe, it, expect, fn, expectCallOrder } from "@coding-adventures/test-bootstrap";
import { latticePlugin, type SsrServer } from "../src/index.js";

describe("latticePlugin", () => {
  it("returns a Vite plugin object with correct name", () => {
    const plugin = latticePlugin();
    expect(plugin.name).toBe("vite-plugin-lattice");
  });

  it("has a transform function", () => {
    const plugin = latticePlugin();
    expect(typeof plugin.transform).toBe("function");
  });

  it("has a handleHotUpdate function", () => {
    const plugin = latticePlugin();
    expect(typeof plugin.handleHotUpdate).toBe("function");
  });

  it("has a configureServer function", () => {
    const plugin = latticePlugin();
    expect(typeof plugin.configureServer).toBe("function");
  });

  describe("transform", () => {
    it("returns null for non-.lattice files", async () => {
      const plugin = latticePlugin();
      const transform = plugin.transform as (code: string, id: string) => Promise<unknown>;
      const ctx = { error: fn() };

      expect(await transform.call(ctx, "body { color: red; }", "app.css")).toBeNull();
      expect(await transform.call(ctx, "const x = 1;", "app.ts")).toBeNull();
      expect(await transform.call(ctx, "<div/>", "app.tsx")).toBeNull();
    });
  });

  describe("options", () => {
    it("accepts empty options", () => {
      expect(() => latticePlugin()).not.toThrow();
    });

    it("accepts minified option", () => {
      expect(() => latticePlugin({ minified: true })).not.toThrow();
    });

    it("accepts indent option", () => {
      expect(() => latticePlugin({ indent: "\t" })).not.toThrow();
    });

    it("accepts both options", () => {
      expect(() => latticePlugin({ minified: true, indent: "    " })).not.toThrow();
    });
  });
});

// ---------------------------------------------------------------------------
// Behaviour through injected host services (no Vite server, fs or console).
// ---------------------------------------------------------------------------

type Transpile = (source: string, opts?: { minified?: boolean; indent?: string }) => string;

function fakeServer(transpile: Transpile) {
  return {
    ssrLoadModule: fn(async (_path: string) => ({ transpileLatticeInBrowser: transpile })),
    close: fn(async () => {}),
  } satisfies SsrServer;
}

type TransformFn = (this: { error: (m: string) => void }, code: string, id: string) => Promise<unknown>;
type HotFn = (ctx: { file: string; modules: unknown[] }) => Promise<unknown>;

describe("latticePlugin with injected services", () => {
  it("transpiles .lattice sources into a style-injecting module", async () => {
    const server = fakeServer((src) => `/*css:${src}*/`);
    const create = fn(async () => server);
    const plugin = latticePlugin({ createServer: create });
    const transform = plugin.transform as TransformFn;
    const result = (await transform.call({ error: fn() }, "$a: 1;", "x.lattice")) as { code: string };
    expect(result.code).toContain(JSON.stringify("/*css:$a: 1;*/"));
    expect(result.code).toContain("document.head.appendChild(style)");
    expect(result.code).toContain("export default css");
  });

  it("creates the headless server once, then loads the transpiler, then reuses it", async () => {
    const server = fakeServer(() => "a{}");
    const create = fn(async () => server);
    const plugin = latticePlugin({ createServer: create });
    const transform = plugin.transform as TransformFn;
    await transform.call({ error: fn() }, "1", "a.lattice");
    await transform.call({ error: fn() }, "2", "b.lattice");
    expect(create).toHaveBeenCalledTimes(1);
    expect(server.ssrLoadModule).toHaveBeenCalledTimes(1);
    expectCallOrder(create, server.ssrLoadModule);
  });

  it("starts only one server for stylesheets transformed together", async () => {
    const create = fn(async () => fakeServer(() => "a{}"));
    const plugin = latticePlugin({ createServer: create });
    const transform = plugin.transform as TransformFn;
    await Promise.all([
      transform.call({ error: fn() }, "1", "a.lattice"),
      transform.call({ error: fn() }, "2", "b.lattice"),
    ]);
    expect(create).toHaveBeenCalledTimes(1);
  });

  it("tries again after the transpiler failed to load", async () => {
    let attempts = 0;
    const create = async () => {
      if (attempts++ === 0) throw new Error("no server");
      return fakeServer(() => "a{}");
    };
    const plugin = latticePlugin({ createServer: create });
    const transform = plugin.transform as TransformFn;
    const ctx = { error: fn() };
    await transform.call(ctx, "1", "a.lattice");
    await transform.call(ctx, "2", "a.lattice");
    expect(ctx.error).toHaveBeenCalledTimes(1);
    expect(attempts).toBe(2);
  });

  it("passes minified and indent options to the transpiler", async () => {
    const seen: Array<{ minified?: boolean; indent?: string } | undefined> = [];
    const server = fakeServer((_src, opts) => {
      seen.push(opts);
      return "";
    });
    const plugin = latticePlugin({ minified: true, indent: "\t", createServer: async () => server });
    await (plugin.transform as TransformFn).call({ error: fn() }, "x", "a.lattice");
    expect(seen).toEqual([{ minified: true, indent: "\t" }]);
  });

  it("uses the dev server from configureServer instead of creating one", async () => {
    const dev = fakeServer(() => "b{}");
    const create = fn(async () => fakeServer(() => ""));
    const plugin = latticePlugin({ createServer: create });
    (plugin.configureServer as (s: unknown) => void)(dev);
    await (plugin.transform as TransformFn).call({ error: fn() }, "x", "a.lattice");
    expect(create).toHaveBeenCalledTimes(0);
    expect(dev.ssrLoadModule).toHaveBeenCalledTimes(1);
  });

  it("reports transpile failures through this.error with the file id", async () => {
    const server = fakeServer(() => {
      throw new Error("bad lattice");
    });
    const ctx = { error: fn() };
    const plugin = latticePlugin({ createServer: async () => server });
    await (plugin.transform as TransformFn).call(ctx, "x", "broken.lattice");
    expect(ctx.error).toHaveBeenCalledTimes(1);
    expect(ctx.error.mock.calls[0]?.[0]).toContain("broken.lattice");
    expect(ctx.error.mock.calls[0]?.[0]).toContain("bad lattice");
  });

  it("uses a generic message when a non-Error is thrown", async () => {
    const server = fakeServer(() => {
      throw "nope";
    });
    const ctx = { error: fn() };
    const plugin = latticePlugin({ createServer: async () => server });
    await (plugin.transform as TransformFn).call(ctx, "x", "broken.lattice");
    expect(ctx.error.mock.calls[0]?.[0]).toContain("Lattice compilation error");
  });

  it("closes only the server it created, in buildEnd", async () => {
    const server = fakeServer(() => "");
    const plugin = latticePlugin({ createServer: async () => server });
    await (plugin.transform as TransformFn).call({ error: fn() }, "x", "a.lattice");
    await (plugin.buildEnd as () => Promise<void>)();
    expect(server.close).toHaveBeenCalledTimes(1);
  });

  it("waits for a slow load before closing, when the build ends early", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const server = fakeServer(() => "a{}");
    const plugin = latticePlugin({
      createServer: async () => {
        await gate;
        return server;
      },
    });
    const transformed = (plugin.transform as TransformFn).call({ error: fn() }, "x", "a.lattice");
    const ended = (plugin.buildEnd as () => Promise<void>)();
    expect(server.close).toHaveBeenCalledTimes(0);
    release();
    await Promise.all([transformed, ended]);
    expect(server.close).toHaveBeenCalledTimes(1);
  });

  it("still closes the server when loading the transpiler failed", async () => {
    const server = fakeServer(() => "");
    server.ssrLoadModule = fn(async () => {
      throw new Error("no transpiler");
    });
    const plugin = latticePlugin({ createServer: async () => server });
    const transformed = (plugin.transform as TransformFn).call({ error: fn() }, "x", "a.lattice");
    await (plugin.buildEnd as () => Promise<void>)();
    await transformed;
    expect(server.close).toHaveBeenCalledTimes(1);
  });

  it("does not close when no server was ever created", async () => {
    const plugin = latticePlugin({ createServer: async () => fakeServer(() => "") });
    await (plugin.buildEnd as () => Promise<void>)();
  });

  it("handleHotUpdate ignores non-lattice files", async () => {
    const readFile = fn((_p: string) => "");
    const plugin = latticePlugin({ readFile });
    const result = await (plugin.handleHotUpdate as HotFn)({ file: "a.ts", modules: [1] });
    expect(result).toBeUndefined();
    expect(readFile).toHaveBeenCalledTimes(0);
  });

  it("handleHotUpdate reads the file, compiles it and returns the modules", async () => {
    const seen: string[] = [];
    const server = fakeServer((src) => {
      seen.push(src);
      return "";
    });
    const readFile = fn((_p: string) => "$v: 2;");
    const plugin = latticePlugin({ readFile, createServer: async () => server });
    const modules = [{ id: 1 }];
    const result = await (plugin.handleHotUpdate as HotFn)({ file: "/p/a.lattice", modules });
    expect(readFile.mock.calls[0]?.[0]).toBe("/p/a.lattice");
    expect(seen).toEqual(["$v: 2;"]);
    expect(result).toBe(modules);
  });

  it("handleHotUpdate logs and returns no modules on a compile error", async () => {
    const server = fakeServer(() => {
      throw new Error("x");
    });
    const log = { error: fn() };
    const plugin = latticePlugin({ readFile: () => "", createServer: async () => server, log });
    const result = await (plugin.handleHotUpdate as HotFn)({ file: "/p/a.lattice", modules: [1] });
    expect(result).toEqual([]);
    expect(log.error).toHaveBeenCalledTimes(1);
    expect(log.error.mock.calls[0]?.[0]).toContain("/p/a.lattice");
  });
});

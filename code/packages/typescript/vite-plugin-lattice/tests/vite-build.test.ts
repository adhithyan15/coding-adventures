/**
 * vite-build.test.ts — what `vite build` actually writes to disk.
 *
 * A tiny app is written to a temporary directory and built by the real Vite
 * with the real plugin.  The rules being tested are about the files a browser
 * receives, so the files are what we read:
 *
 *     dist/index.html        links the stylesheets; no inline <style>
 *     dist/assets/*.css      exactly the compiler's output
 *     dist/assets/*.js       no CSS text, no <style> injector
 */

import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { build } from "vite";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { transpileLatticeInBrowser } from "../../lattice-transpiler/src/browser.ts";
import { latticePlugin, type LatticePluginOptions } from "../src/index.js";

/** Two stylesheets, so that order and code splitting are both visible. */
const BASE = "$ink: #123456;\n.base-rule { color: $ink; }\n";
const LATE = ".late-rule { margin: 0px; }\n";
const APP: Record<string, string> = {
  "index.html": '<!doctype html><html><head><title>t</title></head><body><script type="module" src="/src/main.js"></script></body></html>',
  "src/main.js": 'import "./base.lattice";\nimport "./plain.css";\nimport("./late.js").then((m) => m.run());\n',
  "src/late.js": 'import "./late.lattice";\nexport function run() { document.title = "late"; }\n',
  "src/plain.css": ".plain-rule { top: 0; }\n",
  "src/base.lattice": BASE,
  "src/late.lattice": LATE,
};

async function buildApp(base: string, files: Record<string, string> = APP, options: LatticePluginOptions = {}) {
  const root = mkdtempSync(join(tmpdir(), "lattice-build-"));
  try {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(dirname(join(root, name)), { recursive: true });
      writeFileSync(join(root, name), text);
    }
    const warnings: string[] = [];
    await build({
      root,
      base,
      configFile: false,
      logLevel: "silent",
      plugins: [latticePlugin(options)],
      build: { rollupOptions: { onwarn: (warning) => warnings.push(warning.message) } },
    });
    const assets = readdirSync(join(root, "dist", "assets"));
    const read = (name: string) => readFileSync(join(root, "dist", "assets", name), "utf8");
    return {
      html: readFileSync(join(root, "dist", "index.html"), "utf8"),
      css: new Map(assets.filter((name) => name.endsWith(".css")).map((name) => [name, read(name)])),
      js: assets.filter((name) => name.endsWith(".js")).map(read).join("\n"),
      warnings,
    };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const links = (html: string) => [...html.matchAll(/<link rel="stylesheet"[^>]*href="([^"]+)"/g)].map((m) => m[1]!);
const named = (css: Map<string, string>, stem: string) => [...css.keys()].find((name) => name.startsWith(`${stem}-`))!;

describe("vite build", () => {
  it("writes each stylesheet as a linked .css file holding the compiler's exact output", async () => {
    const out = await buildApp("/site/");
    const base = named(out.css, "base");
    const late = named(out.css, "late");

    expect(out.css.get(base)).toBe(transpileLatticeInBrowser(BASE, { minified: false, indent: "  " }));
    expect(out.css.get(late)).toBe(transpileLatticeInBrowser(LATE, { minified: false, indent: "  " }));

    // After Vite's own stylesheet, in the order the modules would have run.
    const hrefs = links(out.html);
    expect(hrefs).toHaveLength(3);
    expect(out.css.get(hrefs[0]!.replace("/site/assets/", ""))).toContain(".plain-rule");
    expect(hrefs.slice(1)).toEqual([`/site/assets/${base}`, `/site/assets/${late}`]);
    expect(out.html).not.toContain("<style");
  });

  it("leaves no CSS and no style injector in the JavaScript", async () => {
    const out = await buildApp("/");
    for (const text of ["base-rule", "late-rule", "#123456", "data-lattice", 'createElement("style")', "createElement(`style`)"]) {
      expect(out.js).not.toContain(text);
    }
  });

  it("links relative to the page when base is './'", async () => {
    const out = await buildApp("./");
    expect(links(out.html)).toContain(`./assets/${named(out.css, "base")}`);
  });

  it("fails the build when a script asks for a stylesheet's text", async () => {
    const files = { ...APP, "src/main.js": 'import css from "./base.lattice";\ndocument.title = css;\n' };
    await expect(buildApp("/", files)).rejects.toThrow(/default/);
  });

  it("warns about a relative url(), which would now resolve against the asset", async () => {
    const files = { ...APP, "src/base.lattice": '.base-rule { background: url("./cat.png"); }\n' };
    const out = await buildApp("/", files);
    expect(out.warnings.join("\n")).toContain("relative url()");
  });

  it("warns about remote url() and @import", async () => {
    for (const css of [
      '@import url("https://example.test/f.css");\n.a { top: 0px; }\n',
      '.a { background: url("https://example.test/cat.png"); }\n',
      '.a { background: url("//example.test/cat.png"); }\n',
    ]) {
      const out = await buildApp("/", { ...APP, "src/base.lattice": css });
      expect(out.warnings.join("\n")).toContain("remote url()");
      expect(out.warnings.join("\n")).not.toContain("relative url()");
    }
  });

  it("does not warn about same-origin or data references", async () => {
    const files = {
      ...APP,
      "src/base.lattice": '.a { background: url("/cat.png"); }\n.b { background: url("data:image/gif;base64,AA=="); }\n',
    };
    const out = await buildApp("/", files);
    expect(out.warnings.join("\n")).not.toContain("url()");
  });

  // Two stylesheets called x.lattice, with different rules.
  const TWINS = {
    "index.html": APP["index.html"]!,
    "src/main.js": 'import "./one/x.lattice";\nimport "./two/x.lattice";\n',
    "src/one/x.lattice": ".one { top: 0px; }\n",
    "src/two/x.lattice": ".two { top: 0px; }\n",
  };

  it("keeps same-named stylesheets apart by a 16-digit content hash", async () => {
    const out = await buildApp("/", TWINS);
    expect(out.css.size).toBe(2);
    for (const name of out.css.keys()) expect(name).toMatch(/^x-[0-9a-f]{16}\.css$/);
    expect(links(out.html)).toHaveLength(2);
  });

  it("fails the build when one file name would hold two different stylesheets", async () => {
    await expect(buildApp("/", TWINS, { digest: () => "same" })).rejects.toThrow(/different CSS/);
  });

  it("fails the build on a file name that would need escaping in a URL", async () => {
    for (const name of ["a b", "a%20b", "a+b"]) {
      const files = { ...APP, "src/main.js": `import ${JSON.stringify(`./${name}.lattice`)};\n`, [`src/${name}.lattice`]: LATE };
      await expect(buildApp("/", files)).rejects.toThrow(/rename this stylesheet/);
    }
  });
});

import { mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { builtStylesheet } from "./built-stylesheet.js";

describe("builtStylesheet", () => {
  let root: string;
  const dist = () => join(root, "dist");
  const sources = () => join(root, "src");
  const write = (name: string, text: string, seconds: number) => {
    writeFileSync(join(root, name), text);
    utimesSync(join(root, name), seconds, seconds);
  };

  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), "built-stylesheet-"));
    mkdirSync(join(root, "dist", "assets"), { recursive: true });
    mkdirSync(join(root, "src", "styles"), { recursive: true });
    write("src/styles/app.lattice", "", 1000);
    write("dist/assets/app-1.css", ".a {}", 2000);
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  const page = '<link rel="stylesheet" data-lattice href="/base/assets/app-1.css">';

  it("reads the stylesheet the page links", () => {
    write("dist/index.html", page, 2000);
    expect(builtStylesheet(dist(), sources())).toBe(".a {}");
  });

  it("refuses a build older than a source", () => {
    write("dist/index.html", page, 500);
    expect(() => builtStylesheet(dist(), sources())).toThrow(/older than styles/);
  });

  it("refuses a missing build and a page without the link", () => {
    expect(() => builtStylesheet(dist(), sources())).toThrow(/run `npm run build` first/);
    write("dist/index.html", "<head></head>", 2000);
    expect(() => builtStylesheet(dist(), sources())).toThrow(/links no Lattice stylesheet/);
  });
});

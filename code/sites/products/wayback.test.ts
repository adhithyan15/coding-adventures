import { execFileSync } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { DEPLOYED_ROUTES, existsAtHead, lintWayback } from "./claims.ts";
import { parseWaybackCollection, waybackEntries, type WaybackCollection } from "./wayback-model.ts";
import { renderCatalog, renderProductPage } from "./render-products.ts";
import { renderWayback, renderWaybackSubpage } from "./render-wayback.ts";
import { STATUSES, parseProductModel } from "./model.ts";
import { gitExecutable } from "./claims.ts";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../..");
const raw = JSON.parse(await readFile(new URL("./data/wayback.collection", import.meta.url), "utf8"));
const collection = parseWaybackCollection(raw);
const entries = waybackEntries(collection);
const byId = (id: string) => entries.find(e => e.id === id)!;
const slugs = new Set((await readdir(new URL("./data/", import.meta.url))).filter(n => n.endsWith(".product")).map(n => n.replace(/\.product$/, "")));
const mainPage = renderWayback(collection, "");
const zooSection = collection.sections.find(s => s.subpage !== null)!;
const zooPage = renderWaybackSubpage(collection, zooSection, "");
/** Every entry is a card on exactly one of these two pages. */
const page = mainPage + zooPage;
const head = (...paths: string[]) => execFileSync(gitExecutable(), ["ls-tree", "-r", "-t", "--name-only", "HEAD", ...paths], { cwd: repoRoot, encoding: "utf8", maxBuffer: 1 << 30 }).split("\n").filter(Boolean);

describe("wayback model", () => {
  it("has the five sections in the promised order", () => {
    expect(collection.sections.map(s => s.id)).toEqual(["early-computers", "gate-level-cpu-zoo", "historical-languages", "historical-software", "early-web"]);
  });
  it("lists the live labs, with demo links on routes that are really deployed", () => {
    for (const id of ["eniac", "busicom", "arm1"]) {
      expect(byId(id).status).toBe("Live");
      expect(DEPLOYED_ROUTES).toContain(byId(id).demo!.href);
    }
    expect(byId("edsac").year).toBe("1949");
  });
  it("lists the languages and software the owner named", () => {
    for (const id of ["algol-60", "cobol-60", "flow-matic", "dartmouth-basic", "mccarthy-lisp", "apl", "j", "maple", "macsyma", "visicalc", "unix-history", "mycin-2026", "hos00", "game00", "http-0-9", "html-1992", "venture"]) {
      expect(byId(id), id).toBeDefined();
    }
    expect(byId("visicalc").demo!.href).toBe("/visicalc/");
    expect(byId("macsyma").demo!.href).toBe("/macsyma/");
    expect(byId("unix-history").demo!.href).toBe("/unix-history/");
  });
  it("covers every *-gatelevel package that git tracks, grouped by era", () => {
    const tracked = head("code/packages").filter(p => /^code\/packages\/[^/]+\/[^/]*gatelevel[^/]*$/.test(p));
    expect(tracked.length).toBeGreaterThan(40);
    const zoo = collection.sections.find(s => s.id === "gate-level-cpu-zoo")!;
    const listed = new Set(zoo.groups.flatMap(g => g.entries.flatMap(e => e.sources)));
    expect(tracked.filter(p => !listed.has(p))).toEqual([]);
    expect(zoo.groups.map(g => g.title)).toEqual(["1940s and 1950s", "1960s and 1970s", "1980s", "1990s and later"]);
  });
  it("uses only the PF00 status words and gives every year a source", () => {
    for (const e of entries) {
      expect(STATUSES).toContain(e.status);
      expect(e.year === null).toBe(e.yearSource === null);
    }
  });
  it("passes the claims lint against the repository: every path exists at HEAD", () => {
    expect(lintWayback(collection, slugs, { repoRoot })).toEqual([]);
  });
  it("fails the lint on a missing path, an unbacked Live claim and a dangling product link", () => {
    const bad = structuredClone(raw);
    // Addressed by id, not index: prepending an entry must not shift breakage.
    const badById = (id: string) => bad.sections[0].groups[0].entries.find((e: any) => e.id === id)!;
    const [first, second] = [badById("eniac"), badById("edsac")];
    first.sources = ["code/packages/rust/no-such-package"];
    second.status = "Live"; second.demo = { href: "/not-deployed/", label: "x" };
    badById("busicom").product = "nope";
    const problems = lintWayback(parseWaybackCollection(bad), slugs, { repoRoot });
    expect(problems.join("\n")).toMatch(/does not exist at HEAD: code\/packages\/rust\/no-such-package/);
    expect(problems.join("\n")).toMatch(/wayback:edsac: status Live needs a demo on a deployed route/);
    expect(problems.join("\n")).toMatch(/product nope has no product page/);
  });
  it("applies the privacy deny-list to every string", () => {
    const bad = structuredClone(raw);
    bad.intro[0] = "see /Users/someone/notes"; // privacy-lint: allow (deliberate fixture)
    expect(lintWayback(parseWaybackCollection(bad), slugs, { repoRoot }).join("\n")).toMatch(/absolute home path/);
  });
  it("rejects a year without a source, unknown fields, bad status, duplicate ids and unsafe links", () => {
    const mutate = (f: (c: any) => void) => { const c = structuredClone(raw); f(c); return () => parseWaybackCollection(c); };
    const e0 = (c: any) => c.sections[0].groups[0].entries.find((e: any) => e.id === "eniac")!;
    expect(mutate(c => { e0(c).yearSource = null; })).toThrow(/yearSource is required/);
    expect(mutate(c => { e0(c).year = null; })).toThrow(/yearSource is set but year is null/);
    expect(mutate(c => { e0(c).year = "sometime"; })).toThrow(/year/);
    expect(mutate(c => { e0(c).extra = 1; })).toThrow(/unknown field/);
    expect(mutate(c => { e0(c).status = "Shipped"; })).toThrow(/status must be one of/);
    expect(mutate(c => { c.sections[0].groups[0].entries.find((e: any) => e.id === "busicom")!.id = "eniac"; })).toThrow(/duplicates/);
    expect(mutate(c => { e0(c).demo.href = "javascript:alert(1)"; })).toThrow(/link/);
    expect(mutate(c => { e0(c).sources = ["../outside"]; })).toThrow(/relative repository path/);
    expect(mutate(c => { e0(c).sources = []; })).toThrow(/at least one/);
    expect(mutate(c => { c.route = "wayback"; })).toThrow(/route must be/);
  });
});

describe("wayback page", () => {
  it("renders one card per entry, each with a status word, and no script", () => {
    expect(page).not.toContain("<script");
    expect(page).not.toMatch(/\son[a-z]+=/);
    for (const e of entries) {
      expect(page).toContain(`<li class="card" id="${e.id}">`);
    }
    expect((page.match(/class="card"/g) ?? []).length).toBe(entries.length);
    // The zoo's cards are on their own page, linked from a compact index on the main page.
    expect(mainPage).not.toContain('id="gl-edsac"><h');
    expect(zooPage).toContain('<li class="card" id="gl-edsac">');
    expect(mainPage).toContain('href="/coding-adventures/products/wayback/gate-level/#era-1940s-and-1950s"');
    expect(zooPage).toContain('id="era-1940s-and-1950s"');
    expect(mainPage).toContain("EDSAC");
    expect(page).toContain("Status: </span>Live");
  });
  it("opens with the owner's framing", () => {
    expect(page).toContain("a bit of a wayback machine: it brings old technology back to life, to understand and appreciate the ingenuity of the people who built it and the constraints they had to work within");
  });
  it("prefixes demo links with the site base and links sources and specs into the repository", () => {
    expect(page).toContain('href="/coding-adventures/eniac/"');
    expect(page).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/07ab-edsac-simulator.md"');
    expect(page).toContain('href="https://github.com/adhithyan15/coding-adventures/tree/main/code/packages/rust/edsac-gatelevel"');
    expect(page).toContain('href="/coding-adventures/products/venture/"');
  });
  it("omits the year line when no source states a year", () => {
    const card = (id: string) => page.slice(page.indexOf(`id="${id}"`), page.indexOf("</li>", page.indexOf(`id="${id}"`)));
    expect(card("gl-ge225")).not.toContain("Original year");
    expect(card("eniac")).toContain("Original year: </span>1945");
  });
  it("keeps heading levels in order and every section labelled", () => {
    for (const text of [mainPage, zooPage]) {
      const levels = [...text.matchAll(/<h([1-6])[ >]/g)].map(m => Number(m[1]));
      for (let i = 1; i < levels.length; i++) expect(levels[i]! - levels[i - 1]!).toBeLessThanOrEqual(1);
    }
    for (const s of collection.sections) expect(mainPage + zooPage).toContain(`aria-labelledby="${s.id}-title"`);
  });
  it("is reachable from the catalog, the about page and every footer", async () => {
    const products = await Promise.all([...slugs].map(async s => parseProductModel(JSON.parse(await readFile(new URL(`./data/${s}.product`, import.meta.url), "utf8")))));
    const catalog = renderCatalog(products, "");
    expect(catalog).toContain('href="/coding-adventures/products/wayback/"');
    expect(catalog.indexOf("Wayback machine collection")).toBeLessThan(catalog.indexOf('class="line"'));
    expect(renderProductPage(products[0]!, products, "")).toContain('href="/coding-adventures/products/wayback/"');
    const about = await readFile(new URL("./data/pages/about.page", import.meta.url), "utf8");
    expect(about).toContain("[the wayback machine collection](/products/wayback/)");
  });
  it("is deterministic", () => {
    expect(renderWayback(collection, "")).toBe(mainPage);
    expect(renderWaybackSubpage(collection, zooSection, "")).toBe(zooPage);
  });
  it("only claims paths that git tracks (cross-check with the existence probe)", () => {
    for (const e of entries) for (const p of e.sources) expect(existsAtHead(repoRoot, resolve(repoRoot, p)), p).toBe(true);
  });
});

export type { WaybackCollection };

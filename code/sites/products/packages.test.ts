import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { parseProductModel, type ProductModel } from "./model.ts";
import {
  indexPackages, laneLabel, loadPackages, missingSections, packageRung, parsePackages, pendingCount, productPackages,
  slugsOfLine, unmetChecks, type PackageEntry, type PackagesData, type PackagesIndex,
} from "./packages-model.ts";
import {
  ledger, letterOf, packageHref, packageRoutes, packageStrings, productPackageLinks, registryCommand,
  renderLetterPage, renderPackageIndex, renderPackagePage, renderPackages, renderSection,
} from "./render-packages.ts";
import { routePattern } from "./docs-generators.ts";

const DETAILS = [
  "manifest licence MIT and LICENSE present", // 0
  "no LICENSE file in the package", // 1
  "no assurance report", // 2
  "a report is present; its --check and evidence reproduction run in CI only", // 3
  "no dependency reader for this lane yet", // 4
  "third-party runtime dependencies: serde", // 5
];

const cell = (state: number, detail: number): [number, number] => [state, detail];

function floor(overrides: Record<string, [number, number]> = {}): Record<string, [number, number]> {
  return {
    tests: cell(0, 0), F4: cell(1, 2), F5: cell(1, 2), F6: cell(1, 2), F7: cell(0, 0), F8: cell(0, 0), F9: cell(1, 1), F10: cell(1, 2),
    ...overrides,
  };
}

const ALPHA: PackageEntry = {
  slug: "alpha",
  what: "Alpha adds numbers & <b>more</b>.",
  whatFrom: "python/alpha",
  install: { md: "```sh\npip install alpha\n```", truncated: false },
  usage: { md: "Call `add(1, 2)`.\n\n<div>raw</div>\n\n[x](javascript:alert(1)) and [ok](docs/guide.md)", truncated: true },
  readmeSections: { "python/alpha": ["install", "usage"] },
  docs: [{ path: "code/packages/python/alpha/docs/guide.md", title: "The guide", summary: "How." }],
  specs: ["code/specs/10-alpha.md"],
  backlog: [{ id: "VP-1", file: "code/specs/VER-BACKLOG.md", line: "12", text: "Prove alpha" }],
  backlogTotal: 3,
  missingLanes: ["swift", "kotlin"],
  lanes: [
    {
      lane: "python", dir: "alpha", manifestName: "coding-adventures-alpha", version: "0.1.0", local: ["beta"], fromSource: ["beta"],
      floor: floor({ F9: cell(0, 0) }),
    },
    {
      lane: "rust", dir: "alpha", manifestName: "coding_adventures_alpha", thirdParty: ["serde"], local: ["beta"], fromSource: ["gamma", "beta"],
      floor: floor({ F8: cell(1, 5), F10: cell(2, 3), F5: cell(0, 0) }),
      rung: { tier: "bounded(8)", verdict: "report-only", claims: 2, report: "code/packages/rust/alpha/assurance_report.json" },
    },
    {
      lane: "ruby", dir: "alpha_x", fromSource: ["ghost"], unresolvedLocal: ["ghost"], cycle: true,
      floor: floor({ F8: cell(2, 4) }),
      rung: { tier: "tested", verdict: "report-only", claims: 2, report: "code/packages/rust/alpha/assurance_report.json", lane: true },
    },
    { lane: "go", dir: "alpha", manifestProblem: "no go.mod", floor: floor(), rung: { tier: null, why: "the report lists this lane as 'absent', which is not on the ladder", lane: true } },
  ],
};
const BETA: PackageEntry = {
  slug: "beta", what: "", whatFrom: null, readmeSections: {}, docs: [], specs: [], backlog: [], backlogTotal: 0, missingLanes: [],
  lanes: [{ lane: "rust", dir: "beta", version: "0.2.0", floor: floor(), registry: { version: "0.2.0", url: "https://crates.io/crates/beta", provenance: "https://example.com/attest" }, manifestName: "beta" }],
};
const GAMMA: PackageEntry = {
  slug: "9lives", what: "Starts with a digit, so it lists under 0-9.", whatFrom: "rust/9lives", readmeSections: {}, docs: [], specs: [], backlog: [], backlogTotal: 0, missingLanes: [],
  lanes: [{ lane: "rust", dir: "9lives", floor: floor() }],
};

const DATA: PackagesData = {
  schemaVersion: 1,
  commit: "a".repeat(40),
  commitDate: "2026-12-01",
  hostLanes: ["kotlin", "python", "rust", "swift"],
  projectDirs: [],
  details: DETAILS,
  rootLicence: false,
  directories: 6,
  packages: [GAMMA, ALPHA, BETA],
};

function product(slug: string, line: string, paths: string[], name = slug): ProductModel {
  return parseProductModel({
    slug, name, line, status: "Ready", evidence: [{ badge: "Tested", path: paths[0] ?? "code/x", note: "n" }],
    pitch: "p", why: "w", how: ["h"], demo: { kind: "none", href: "", label: "" }, commands: [], limitations: ["l"],
    timeline: [], paths, builtFrom: [], usedBy: [], posts: [],
  }, `${slug}.product`);
}
const MODELS = [
  product("tool", "Developer Infrastructure", ["code/packages/python/alpha", "code/packages/rust/Beta/src/lib.rs", "code/specs/x.md"], "The tool"),
  product("other", "Trust & Security", ["code/packages/rust/beta"]),
];

const css = ".x{}";
const index = (only: ReadonlySet<string> | null = null): PackagesIndex => indexPackages(DATA, MODELS, only);
const bySlug = new Map(MODELS.map(model => [model.slug, model]));

describe("package data", () => {
  it("accepts the data and refuses a bad schema, slug, duplicate or check cell", () => {
    expect(parsePackages(JSON.parse(JSON.stringify(DATA))).packages).toHaveLength(3);
    const bad = (mutate: (data: any) => void) => {
      const copy = JSON.parse(JSON.stringify(DATA));
      mutate(copy);
      return () => parsePackages(copy);
    };
    expect(bad(d => { d.schemaVersion = 2; })).toThrow(/schemaVersion/);
    expect(bad(d => { d.commit = "abc"; })).toThrow(/40-hex/);
    expect(bad(d => { d.details = null; })).toThrow(/arrays/);
    expect(bad(d => { d.packages[0].slug = "Bad Slug"; })).toThrow(/bad package slug/);
    expect(bad(d => { d.packages[1].slug = "9lives"; })).toThrow(/duplicate package/);
    expect(bad(d => { d.packages[1].lanes = []; })).toThrow(/required/);
    expect(bad(d => { d.packages[1].lanes[0].floor.F4 = [3, 0]; })).toThrow(/bad F4 cell/);
    expect(bad(d => { d.packages[1].lanes[0].floor.F4 = [0, 99]; })).toThrow(/bad F4 cell/);
    expect(() => parsePackages(null)).toThrow(/schemaVersion/);
    expect(bad(d => { d.directories = 7; })).toThrow(/7 package directories but 6 lane rows/);
  });

  it("refuses unsafe URLs and paths that the pages turn into links", () => {
    const bad = (mutate: (data: any) => void) => {
      const copy = JSON.parse(JSON.stringify(DATA));
      mutate(copy);
      return () => parsePackages(copy);
    };
    const beta = (d: any) => d.packages.find((p: any) => p.slug === "beta");
    const alpha = (d: any) => d.packages.find((p: any) => p.slug === "alpha");
    expect(bad(d => { beta(d).lanes[0].registry.url = "javascript:alert(1)"; })).toThrow(/registry\.url/);
    expect(bad(d => { beta(d).lanes[0].registry.url = 'https://x.example/a"b'; })).toThrow(/registry\.url/);
    expect(bad(d => { beta(d).lanes[0].registry.provenance = "http://example.com/x"; })).toThrow(/provenance/);
    expect(bad(d => { alpha(d).whatFrom = "../etc"; })).toThrow(/whatFrom/);
    expect(bad(d => { alpha(d).docs[0].path = "/abs/path"; })).toThrow(/docs\[0\]\.path/);
    expect(bad(d => { alpha(d).specs[0] = 'a"b'; })).toThrow(/specs\[0\]/);
    expect(bad(d => { alpha(d).backlog[0].file = "a b"; })).toThrow(/backlog\[0\]\.file/);
    expect(bad(d => { alpha(d).backlog[0].line = "x1"; })).toThrow(/backlog\[0\]\.line/);
    expect(bad(d => { alpha(d).backlog[0].line = "0"; })).toThrow(/backlog\[0\]\.line/);
    expect(bad(d => { alpha(d).lanes[1].rung.report = "a/../b"; })).toThrow(/rung\.report/);
  });

  it("loads the file from the data directory", () => {
    const dir = mkdtempSync(join(tmpdir(), "pkgs-"));
    writeFileSync(join(dir, "portfolio-packages.json"), JSON.stringify(DATA));
    expect((loadPackages(dir) as PackagesData).commitDate).toBe("2026-12-01");
  });

  it("maps products to packages by path, normalising names, and ignores non-package paths", () => {
    const mapped = productPackages(MODELS, new Set(["alpha", "beta", "9lives"]));
    expect(mapped.get("tool")).toEqual(["alpha", "beta"]);
    expect(mapped.get("other")).toEqual(["beta"]);
  });

  it("indexes built-from and used-by, and drops links to packages outside the scope", () => {
    const full = index();
    expect(full.builtFrom.get("alpha")).toEqual(["beta"]); // every lane's local deps, as page keys
    const withBeta = indexPackages({ ...DATA, packages: [...DATA.packages] }, MODELS, new Set(["alpha", "beta"]));
    expect(withBeta.builtFrom.get("alpha")).toEqual(["beta"]);
    expect(withBeta.usedBy.get("beta")).toEqual(["alpha"]);
    expect(withBeta.data.packages.map(pkg => pkg.slug)).toEqual(["alpha", "beta"]);
    expect(withBeta.products.get("beta")).toEqual(["other", "tool"]);
    expect(withBeta.bySlug.has("9lives")).toBe(false);
  });

  it("selects a product line's packages for the staged rollout and refuses an unknown line", () => {
    expect([...slugsOfLine("Developer Infrastructure", MODELS, DATA)].sort()).toEqual(["alpha", "beta"]);
    expect([...slugsOfLine("Trust & Security", MODELS, DATA)]).toEqual(["beta"]);
    expect(() => slugsOfLine("Nope", MODELS, DATA)).toThrow(/unknown product line/);
  });

  it("labels lanes, groups unmet checks and counts what is pending", () => {
    expect(laneLabel(ALPHA.lanes[0]!, "alpha")).toBe("python");
    expect(laneLabel(ALPHA.lanes[2]!, "alpha")).toBe("ruby (alpha_x)");
    const unmet = unmetChecks(ALPHA, DETAILS);
    const f9 = unmet.find(item => item.check === "F9")!;
    expect(f9.detail).toBe("no LICENSE file in the package");
    expect(f9.lanes).toEqual(["rust", "ruby (alpha_x)", "go"]);
    expect(unmet.map(item => item.check)).toEqual([...unmet.map(item => item.check)].sort((a, b) => ["tests", "F4", "F5", "F6", "F7", "F8", "F9", "F10"].indexOf(a) - ["tests", "F4", "F5", "F6", "F7", "F8", "F9", "F10"].indexOf(b)));
    expect(unmet.find(item => item.check === "F8")!.lanes).toEqual(["rust"]);
    expect(missingSections(ALPHA)).toEqual(["limitations"]);
    expect(missingSections(BETA)).toEqual(["install", "usage", "limitations"]);
    expect(pendingCount(ALPHA, DETAILS)).toBe(unmet.length + 1 + 0 + 3 + 2);
    expect(pendingCount(BETA, DETAILS)).toBeGreaterThan(3);
  });

  it("takes a package's rung from a lane that has its own report, never from a lane row", () => {
    expect(packageRung(ALPHA)!.rung.tier).toBe("bounded(8)");
    expect(packageRung(BETA)).toBeNull();
    expect(packageRung({ ...ALPHA, lanes: [ALPHA.lanes[2]!] })).toBeNull();
  });
});

describe("package pages", () => {
  const idx = indexPackages(DATA, MODELS, null);
  const page = (pkg: PackageEntry) => renderPackagePage(pkg, idx, css, bySlug).html;

  it("routes every package under /products/packages/<name>/ and groups letters", () => {
    expect(packageHref("alpha")).toBe("/coding-adventures/products/packages/alpha/");
    expect(letterOf("alpha")).toBe("a");
    expect(letterOf("9lives")).toBe("0-9");
    expect(packageRoutes(idx)).toEqual([
      "/products/packages/index.html",
      "/products/package-index/0-9/index.html", "/products/package-index/a/index.html", "/products/package-index/b/index.html",
      "/products/packages/9lives/index.html", "/products/packages/alpha/index.html", "/products/packages/beta/index.html",
    ]);
    expect(renderPackages(idx, MODELS, css, null).map(item => item.route).sort()).toEqual([...packageRoutes(idx)].sort());
  });

  it("states what the repository computes: check states, the rung, and what is pending", () => {
    const out = page(ALPHA);
    expect(out).toContain('<td class="ok">met</td>');
    expect(out).toContain('<td class="no">not met</td>');
    expect(out).toContain('<td class="nc">not yet</td>');
    expect(out).toContain("bounded(8)");
    expect(out).toContain("report-only");
    expect(out).toContain("A checked certificate for every input up to size 8");
    expect(out).toContain("(a lane: every claim of the parent report is at most tested)");
    expect(out).toContain("no rung. the report lists this lane as");
    expect(out).toContain("F1 to F3, F11 and F12 are not computed yet in any lane");
    expect(out).toContain("no swift implementation; no kotlin implementation");
    expect(out).toContain("and 2 more rows in the backlog files");
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/VER-BACKLOG.md#L12"');
    expect(out).toContain("third-party runtime dependencies: serde");
    expect(out).toContain("<h3>Not documented yet</h3><ul><li>A <code>## Limitations</code> section in the README</li></ul>");
  });

  it("says Not published yet when nothing is recorded, and shows no command", () => {
    const out = page(ALPHA);
    expect(out).toContain("<strong>Not published yet.</strong>");
    expect(out).not.toContain("pip install coding-adventures-alpha");
    expect(out).toContain("Use from source");
    expect(out).toContain("<code>rust/alpha</code>");
    expect(out).toContain("paths under code/packages/");
    expect(out).toContain("a dependency cycle was cut");
    expect(page(BETA)).toContain("self-contained");
    expect(out).toContain("in-repo but no directory in this lane: ghost");
    expect(out).toContain("not computed yet (no go.mod)");
  });

  it("shows the registry command, link and provenance only for a recorded publication", () => {
    const out = page(BETA);
    expect(out).not.toContain("Not published yet");
    expect(out).toContain("<pre tabindex=\"0\" role=\"region\" aria-label=\"rust install command, scrolls horizontally\"><code>cargo add beta@0.2.0</code></pre>");
    expect(out).toContain('href="https://crates.io/crates/beta"');
    expect(out).toContain('href="https://example.com/attest">provenance</a>');
  });

  it("builds a command per ecosystem and none without a name, a record or a template", () => {
    const lane = (name: string, extra = {}) => ({ lane: name, dir: "x", manifestName: "n", floor: {}, registry: { version: "1.2.3", url: "https://r" }, ...extra });
    const commands = Object.fromEntries(["rust", "typescript", "python", "ruby", "go", "elixir", "dart", "csharp", "fsharp", "haskell", "lua", "perl", "ocaml"].map(name => [name, registryCommand(lane(name))]));
    expect(commands.rust).toBe("cargo add n@1.2.3");
    expect(commands.typescript).toBe("npm install n@1.2.3");
    expect(commands.python).toBe("pip install n==1.2.3");
    expect(commands.ruby).toBe("gem install n -v 1.2.3");
    expect(commands.go).toBe("go get n@v1.2.3");
    expect(commands.elixir).toBe('{:n, "~> 1.2.3"}');
    expect(commands.dart).toBe("dart pub add n:1.2.3");
    expect(commands.csharp).toBe("dotnet add package n --version 1.2.3");
    expect(commands.fsharp).toBe(commands.csharp);
    expect(commands.haskell).toBe("cabal install n-1.2.3");
    expect(commands.lua).toBe("luarocks install n 1.2.3");
    expect(commands.perl).toBe("cpanm n");
    expect(commands.ocaml).toBe("opam install n.1.2.3");
    expect(registryCommand(lane("c"))).toBeNull();
    expect(registryCommand(lane("rust", { manifestName: undefined }))).toBeNull();
    expect(registryCommand(lane("rust", { registry: undefined }))).toBeNull();
    const published = renderPackagePage({ ...BETA, lanes: [{ ...BETA.lanes[0]!, lane: "c" }] }, idx, css, bySlug).html;
    expect(published).toContain('href="https://crates.io/crates/beta"');
  });

  it("is not on the ladder when no lane has a report, and implies no rung", () => {
    const out = page(BETA);
    expect(out).toContain("<strong>Not on the ladder yet.</strong>");
    expect(out).toContain("Not on the ladder yet</li>");
    expect(out).not.toContain("report-only");
  });

  it("marks missing README text as not documented yet and a missing first paragraph as pending", () => {
    const out = page(BETA);
    expect(out).toContain("Not documented yet. The README has no opening paragraph.");
    expect(out).toContain("<li>A first paragraph in the README</li>");
    expect(out).toContain("No <code>## Install</code> section in the README: not documented yet.");
    expect(out).toContain("No <code>## Usage</code> section in the README: not documented yet.");
    expect(out).toContain("No <code>## Limitations</code> section in the README: not documented yet.");
    expect(out).toContain("Floor checks not met");
  });

  it("escapes package text and renders README sections without raw HTML or unsafe links", () => {
    const out = page(ALPHA);
    expect(out).toContain("Alpha adds numbers &amp; &lt;b&gt;more&lt;/b&gt;.");
    expect(out).not.toContain("<b>more</b>");
    expect(out).not.toContain("<div>raw</div>");
    expect(out).not.toContain("javascript:");
    expect(out).toContain("<code>add(1, 2)</code>");
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/packages/python/alpha/docs/guide.md"');
    expect(out).toContain("Shortened here. The rest is in the");
    expect(out).toContain('<figcaption>sh</figcaption>');
    expect(out).not.toContain("<script");
    const html = renderSection({ md: "x", truncated: false }, "code/packages/python/alpha/README.md");
    expect(html).not.toContain("Shortened");
  });

  it("survives a README with 2,000 nested block quotes", () => {
    const md = `${"> ".repeat(2000)}deep text <b>x</b>`;
    const out = renderSection({ md, truncated: false }, "code/packages/python/alpha/README.md");
    expect(out).toContain("deep text");
    expect(out).not.toContain("<b>x</b>");
  });

  it("never emits the literal Forme asset placeholder that a README may quote", () => {
    const quoting = { ...ALPHA, usage: { md: "Write `forme-asset:abc` in the source.\n\n```\nforme-asset:x\n```", truncated: false } };
    const out = renderPackagePage(quoting, idx, css, bySlug).html;
    expect(out).not.toContain("forme-asset:");
    expect(out).toContain("forme-asset&#58;abc");
  });

  it("shares one floor-check row between lanes with the same results", () => {
    const twin = { ...ALPHA, lanes: [ALPHA.lanes[0]!, { ...ALPHA.lanes[0]!, lane: "dart" }, { ...ALPHA.lanes[1]!, lane: "swift" }] };
    const out = renderPackagePage(twin, idx, css, bySlug).html;
    expect(out).toContain('<tr><th scope="row">python, dart</th>');
    expect(out).toContain('<tr><th scope="row">swift</th>');
  });

  it("shares one use-from-source row between lanes with the same dependencies and shape", () => {
    const twin = { ...ALPHA, lanes: [ALPHA.lanes[0]!, { ...ALPHA.lanes[0]!, lane: "dart" }, { ...ALPHA.lanes[0]!, lane: "swift" }] };
    const out = renderPackagePage(twin, idx, css, bySlug).html;
    expect(out).toContain("<code>python/alpha</code>, <code>dart/alpha</code>, <code>swift/alpha</code>");
    expect(out.match(/<th scope="row"><code>/g)).toHaveLength(1);
  });

  it("lists lanes, docs, specs, built from, used by and products", () => {
    const withBeta = indexPackages(DATA, MODELS, null);
    const out = renderPackagePage(ALPHA, withBeta, css, bySlug).html;
    expect(out).toContain("4 lane directories");
    expect(out).toContain('<a href="/coding-adventures/products/packages/beta/">beta</a>');
    expect(out).toContain('href="/coding-adventures/products/tool/">The tool</a>');
    expect(out).toContain("The guide");
    expect(out).toContain("<code>10-alpha.md</code>");
    expect(out).toContain("<strong>Used by:</strong> no in-repo package.");
    expect(renderPackagePage(GAMMA, withBeta, css, bySlug).html).toContain("<strong>Products:</strong> no product page names this package yet.");
    // python and go share no row (their F5 and F9 differ); python, ruby-less lanes with equal results do.
    expect(out.match(/<tr><th scope="row">/g)!.length).toBeLessThan(ALPHA.lanes.length + 5);
  });

  it("is deterministic and carries a canonical URL, a title and the as-of commit", () => {
    const first = renderPackagePage(ALPHA, idx, css, bySlug);
    expect(renderPackagePage(ALPHA, idx, css, bySlug).html).toBe(first.html);
    expect(first.canonicalUrl).toBe("https://adhithyan15.github.io/coding-adventures/products/packages/alpha/");
    expect(first.html).toContain("<title>alpha · Coding Adventures packages</title>");
    expect(first.html).toContain("<code>aaaaaaaaaaa</code>");
    expect(first.html).not.toContain("<script");
  });

  it("describes a package with no README paragraph from its lane count", () => {
    expect(renderPackagePage(BETA, idx, css, bySlug).description).toContain("1 lane directory");
  });
});

describe("package index", () => {
  const idx = indexPackages(DATA, MODELS, null);

  it("counts every check over every lane and shows the pending checks as not computed", () => {
    const rows = ledger(idx);
    const f9 = rows.find(row => row.id === "F9")!;
    expect(f9.counts).toEqual([1, 5, 0]);
    expect(rows.find(row => row.id === "F8")!.counts).toEqual([4, 1, 1]);
    const out = renderPackageIndex(idx, MODELS, css, null).html;
    expect(out).toContain("F12 <span class=\"muted\">Supply chain</span></th><td>0</td><td>0</td><td>6</td>");
  });

  it("says Licence: not chosen yet only while the repository has no LICENSE at its root", () => {
    const out = renderPackageIndex(idx, MODELS, css, null).html;
    expect(out).toContain("Licence: not chosen yet.");
    expect(out).toContain("not met in 5 of 6 lane directories");
    const chosen = renderPackageIndex(indexPackages({ ...DATA, rootLicence: true }, MODELS, null), MODELS, css, null).html;
    expect(chosen).not.toContain("not chosen yet");
    expect(chosen).toContain("F9 is still per package: 1 of 6");
  });

  it("reports the rung distribution and that everything else is not on the ladder", () => {
    const out = renderPackageIndex(idx, MODELS, css, null).html;
    expect(out).toContain("1 package has an assurance report and a rung (bounded(8): 1)");
    expect(out).toContain("not on the ladder yet");
    const none = renderPackageIndex(indexPackages({ ...DATA, packages: [BETA] }, MODELS, null), MODELS, css, null).html;
    expect(none).toContain("No package has an assurance report, so none is on the claim ladder.");
  });

  it("groups by product line and first letter, with a scope note while rolling out", () => {
    const out = renderPackageIndex(idx, MODELS, css, "Only some packages have pages.").html;
    expect(out).toContain('<h3 id="line-developer-infrastructure">Developer Infrastructure</h3>');
    expect(out).toContain("The tool</a> <span class=\"muted\">2 packages</span>");
    expect(out).toContain('<h3 id="line-trust-security">Trust &amp; Security</h3>');
    expect(out).not.toContain('id="line-learn"');
    expect(out).toContain('href="/coding-adventures/products/package-index/a/"');
    expect(out).toContain('href="/coding-adventures/products/package-index/0-9/"');
    expect(out).toContain("Only some packages have pages.");
    expect(out).toContain("3 names in 6 directories");
    expect(out).toContain("Not published yet");
    expect(out).not.toContain("<script");
  });

  it("lists every name of a letter with its lanes, product and rung", () => {
    const out = renderLetterPage("a", idx, bySlug, css).html;
    expect(out).toContain('<a href="/coding-adventures/products/packages/alpha/">alpha</a> <span class="muted">4 lanes · The tool · rung bounded(8)</span>');
    expect(out).not.toContain(">beta<");
    const beta = renderLetterPage("b", idx, bySlug, css).html;
    expect(beta).toContain("1 lane ·");
    expect(beta).toContain("other, The tool");
  });

  it("links a product page's packages", () => {
    expect(productPackageLinks("tool", idx)).toContain('<a href="/coding-adventures/products/packages/alpha/">alpha</a>');
    expect(productPackageLinks("tool", idx)).toContain("2 packages named by this product");
    expect(productPackageLinks("nobody", idx)).toBe("");
  });

  it("collects the text a page copies from the repository for the privacy lint", () => {
    const strings = packageStrings(idx);
    expect(strings).toContain("The guide");
    expect(strings).toContain("serde");
    expect(strings).toContain("Prove alpha");
    expect(strings).not.toContain("");
  });

  it("generalises package routes in the site route table", () => {
    expect(routePattern("/products/packages/alpha/index.html")).toBe("/products/packages/<package>/");
    expect(routePattern("/products/packages/index.html")).toBe("/products/packages/");
    expect(routePattern("/products/package-index/a/index.html")).toBe("/products/package-index/<letter>/");
    expect(routePattern("/products/kiln/index.html")).toBe("/products/<product>/");
  });
});

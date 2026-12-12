/**
 * docs-generators.ts — docs pages that are computed from the repository (PF-021).
 *
 * A docs entry whose `source` is `{ "generated": "<id>" }` has no Markdown
 * file behind it: the page is a report on the repository itself.  Two exist:
 *
 *   cli-builder-usage   every program and package that depends on CLI Builder,
 *                       and every CLI spec JSON file in the repository
 *   forme-built-with    every site Forme builds, these docs, and every
 *                       `forme-*` package with its role
 *
 * Nothing in a generated page is typed by hand.  The counts come from the
 * repository at build time: tracked file lists and `git grep`, read through the
 * small `RepoIo` interface below so the unit tests can feed the generators a
 * fixture repository instead of the real one.
 *
 * How "depends on CLI Builder" is decided.  Each language declares its
 * dependencies in its own manifest, in its own way, so the rules are a table
 * (`MANIFEST_RULES`) with one pattern per manifest type, written to match a
 * real dependency line and nothing else.  A manifest that merely mentions the
 * words (a description, a workspace member list, a comment) does not count.
 *
 * How "is a CLI spec" is decided.  The CLI Builder specification (section 2.1)
 * says a spec is a JSON object whose `cli_builder_spec_version` is a string and
 * whose `name` is a string.  A file qualifies only when it parses as JSON and
 * has exactly those identifying fields at the top level; files that merely
 * contain the key somewhere (a test fixture holding a spec as a string, say)
 * are reported separately as "not counted".
 */

import { execFileSync } from "node:child_process";
import { readRegularFile } from "./safe-read.ts";
import { posix, resolve } from "node:path";
import { BASE, attr, html } from "./site-shell.ts";
import { githubUrl, type PageHeading } from "./docs-markdown.ts";
import { gitExecutable } from "./claims.ts";

// ─── repository access ──────────────────────────────────────────────────

export interface RepoIo {
  /** Every tracked file, repository-relative with forward slashes, sorted. */
  readonly files: () => readonly string[];
  readonly read: (path: string) => string;
  /**
   * Tracked files whose text matches `pattern` (an extended regular expression
   * without lookaround; `ignoreCase` makes it case-insensitive) and whose path
   * matches one of the glob `pathspecs` (`**` = any depth, `*` = within one
   * segment).  Sorted.
   */
  readonly grep: (pattern: string, pathspecs: readonly string[], ignoreCase: boolean) => readonly string[];
}

/** The real repository: `git ls-files` and `git grep` over the working tree, files read from disk. */
export function gitRepoIo(repoRoot: string): RepoIo {
  const root = resolve(repoRoot);
  let listing: string[] | null = null;
  // Each distinct grep is run once per `RepoIo`, like the listing above: one
  // build is one snapshot of the repository, and a page that asks the same
  // question twice (the docs render, then the determinism check that renders
  // again) should not pay for `git grep` twice.  On a slow CI runner one
  // repository-wide grep has cost over a minute.
  const greps = new Map<string, readonly string[]>();
  const runGrep = (pattern: string, pathspecs: readonly string[], ignoreCase: boolean): readonly string[] => {
    const args = ["grep", "-l", "-z", "-I", "-E", ...(ignoreCase ? ["-i"] : []), "-e", pattern, "--", ...pathspecs.map(spec => `:(glob)${spec}`)];
    try {
      return execFileSync(gitExecutable(), args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 }).split("\0").filter(name => name !== "").sort();
    } catch (error) {
      // `git grep` exits 1 when nothing matches, which is an answer, not a failure.
      if ((error as { status?: number }).status === 1) return [];
      throw error;
    }
  };
  return {
    files: () => {
      listing ??= execFileSync(gitExecutable(), ["ls-files", "-z"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 29 })
        .split("\0").filter(name => name !== "").sort();
      return listing;
    },
    read: path => readRegularFile(root, path),
    grep: (pattern, pathspecs, ignoreCase) => {
      const key = JSON.stringify([pattern, pathspecs, ignoreCase]);
      let found = greps.get(key);
      if (found === undefined) {
        found = Object.freeze(runGrep(pattern, pathspecs, ignoreCase));
        greps.set(key, found);
      }
      return found;
    },
  };
}

/** An in-memory repository for tests: `files` maps path to text. */
export function memoryRepoIo(files: Readonly<Record<string, string>>): RepoIo {
  const paths = Object.keys(files).sort();
  // Glob → RegExp, token by token: `**/` is any directories (or none), `*` stays inside one segment.
  const matches = (path: string, spec: string): boolean => {
    const source = spec.split(/(\*\*\/|\*\*|\*)/).map(token =>
      token === "**/" ? "(?:.*/)?" : token === "**" ? ".*" : token === "*" ? "[^/]*" : token.replace(/[.+^${}()|[\]\\]/g, "\\$&")).join("");
    return new RegExp(`^${source}$`).test(path);
  };
  return {
    files: () => paths,
    read: path => {
      const text = files[path];
      if (text === undefined) throw new Error(`memory repo: no such file ${path}`);
      return text;
    },
    grep: (pattern, pathspecs, ignoreCase) => {
      const re = new RegExp(pattern, ignoreCase ? "i" : "");
      return paths.filter(path => pathspecs.some(spec => matches(path, spec)) && re.test(files[path]!));
    },
  };
}

// ─── what the generators know about the site ───────────────────────────

export interface GeneratedPage {
  readonly html: string;
  readonly headings: readonly PageHeading[];
}

/** One docs-bearing product, as the "Built with Forme" page lists it. */
export interface DocsInventory {
  readonly product: string;
  readonly name: string;
  readonly pages: readonly { readonly slug: string; readonly title: string }[];
}

/** What this site publishes, known before any page is rendered. */
export interface SiteInventory {
  /** Every route of the products site (`/products/index.html`, ...). */
  readonly routes: readonly string[];
  readonly docs: readonly DocsInventory[];
}

export interface GeneratorInput {
  readonly io: RepoIo;
  readonly inventory: SiteInventory;
}

export type Generator = (input: GeneratorInput) => GeneratedPage;

// ─── shared HTML helpers ────────────────────────────────────────────────

const LANGUAGE_NAMES: Readonly<Record<string, string>> = {
  csharp: "C#", fsharp: "F#", typescript: "TypeScript", javascript: "JavaScript", dotnet: "dotnet",
  python: "Python", ruby: "Ruby", rust: "Rust", go: "Go", java: "Java", kotlin: "Kotlin", swift: "Swift",
  dart: "Dart", elixir: "Elixir", haskell: "Haskell", perl: "Perl", lua: "Lua", wasm: "WebAssembly",
};

export function languageName(id: string): string {
  return LANGUAGE_NAMES[id] ?? id.charAt(0).toUpperCase() + id.slice(1);
}

function link(path: string, label: string = path): string {
  return `<a href="${attr(githubUrl(path))}">${html(label)}</a>`;
}

/** A small accumulator that numbers nothing and remembers the headings it wrote. */
class Page {
  readonly headings: PageHeading[] = [];
  private readonly parts: string[] = [];
  heading(level: 2 | 3, id: string, text: string, extra = ""): void {
    this.headings.push({ level, id, text });
    this.parts.push(`<h${level} id="${attr(id)}">${html(text)}${extra} <a class="anchor" href="#${attr(id)}" aria-label="Link to this section">#</a></h${level}>`);
  }
  raw(fragment: string): void { this.parts.push(fragment); }
  done(): GeneratedPage { return { html: `${this.parts.join("\n")}\n`, headings: this.headings }; }
}

function table(head: readonly string[], rows: readonly (readonly string[])[], label: string): string {
  return `<div class="table-scroll" role="region" aria-label="${attr(label)}" tabindex="0"><table><thead><tr>${head.map(h => `<th scope="col">${html(h)}</th>`).join("")}</tr></thead><tbody>${rows.map(r => `<tr>${r.map((cell, i) => i === 0 ? `<th scope="row">${cell}</th>` : `<td>${cell}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`;
}

// ─── CLI Builder usage ──────────────────────────────────────────────────

/** A program or package whose manifest depends on CLI Builder. */
export interface Dependent {
  /** `program` (under code/programs) or `package` (under code/packages). */
  readonly kind: "program" | "package";
  readonly language: string;
  readonly name: string;
  /** The project directory. */
  readonly dir: string;
  /** Manifest files that carry the dependency (a project may have several). */
  readonly manifests: readonly string[];
}

/** A manifest type and the pattern that matches a genuine dependency on CLI Builder in it. */
interface ManifestRule {
  /** Glob (see `RepoIo.grep`) selecting this manifest type. */
  readonly glob: string;
  /** Matches a dependency line; applied to the manifest text with comment lines removed. */
  readonly dependency: RegExp;
}

export const MANIFEST_RULES: readonly ManifestRule[] = [
  { glob: "**/package.json", dependency: /"@coding-adventures\/cli-builder"\s*:/ },
  { glob: "**/Cargo.toml", dependency: /^\s*cli-builder\s*(?:=|\.)/m },
  { glob: "**/go.mod", dependency: /^\s*(?:require\s+)?github\.com\/adhithyan15\/coding-adventures\/code\/packages\/go\/cli-builder\s+v/m },
  { glob: "**/pyproject.toml", dependency: /^\s*"coding-adventures-cli-builder\b/m },
  { glob: "**/*.gemspec", dependency: /add_(?:runtime_)?dependency\s+["']coding_adventures_cli_builder["']/ },
  { glob: "**/Gemfile", dependency: /^\s*gem\s+["']coding_adventures_cli_builder["']/m },
  { glob: "**/mix.exs", dependency: /\{:coding_adventures_cli_builder\b/ },
  { glob: "**/*.csproj", dependency: /<ProjectReference\s+Include="[^"]*\/cli-builder\/[^"]*"/ },
  { glob: "**/*.fsproj", dependency: /<ProjectReference\s+Include="[^"]*\/cli-builder\/[^"]*"/ },
  { glob: "**/pubspec.yaml", dependency: /^\s+coding_adventures_cli_builder\s*:/m },
  { glob: "**/build.gradle", dependency: /["']com\.codingadventures:cli-builder["']/ },
  { glob: "**/build.gradle.kts", dependency: /["']com\.codingadventures:cli-builder["']/ },
  { glob: "**/Package.swift", dependency: /\.package\(\s*path:\s*"[^"]*\/swift\/cli-builder"/ },
  { glob: "**/*.cabal", dependency: /^\s*,?\s*cli-builder\s*(?:,|$)/m },
  { glob: "**/cpanfile", dependency: /^\s*requires\s+['"]CodingAdventures::CliBuilder['"]/m },
  { glob: "**/Makefile.PL", dependency: /['"]CodingAdventures::CliBuilder['"]\s*=>/ },
  { glob: "**/*.rockspec", dependency: /["']coding-adventures-cli-builder["']/ },
];

/** CLI Builder's own lanes are not "uses of CLI Builder". */
const OWN_LANE = /^code\/packages\/[^/]+\/cli[-_]builder(?:\/|$)/;

function stripComments(text: string): string {
  return text.split("\n").filter(line => !/^\s*(?:#|\/\/|--)/.test(line)).join("\n");
}

/** `code/programs/<lang>/<name>/...` and `code/packages/<lang>/<name>/...` → kind, language, name. */
function locate(path: string): { kind: "program" | "package"; language: string; name: string; dir: string } | null {
  const match = /^code\/(programs|packages)\/([^/]+)\/([^/]+)\//.exec(path);
  if (match === null) return null;
  return { kind: match[1] === "programs" ? "program" : "package", language: match[2]!, name: match[3]!, dir: `code/${match[1]}/${match[2]}/${match[3]}` };
}

export function findDependents(io: RepoIo): Dependent[] {
  const byDir = new Map<string, { located: NonNullable<ReturnType<typeof locate>>; manifests: string[] }>();
  for (const rule of MANIFEST_RULES) {
    for (const path of io.grep("cli[-_.]?builder", [rule.glob], true)) {
      if (OWN_LANE.test(path)) continue;
      const located = locate(path);
      if (located === null) continue;
      if (!rule.dependency.test(stripComments(io.read(path)))) continue;
      const entry = byDir.get(located.dir) ?? { located, manifests: [] };
      entry.manifests.push(path);
      byDir.set(located.dir, entry);
    }
  }
  return [...byDir.values()]
    .map(({ located, manifests }) => ({ ...located, manifests: [...new Set(manifests)].sort() }))
    .sort((a, b) => a.language.localeCompare(b.language) || a.kind.localeCompare(b.kind) || a.name.localeCompare(b.name));
}

/** A JSON file that is a CLI Builder spec. */
export interface SpecFile {
  readonly path: string;
  /** The spec's own `name` (the program it describes). */
  readonly name: string;
  /** Language folder, or `shared` for specs that sit outside any language. */
  readonly language: string;
  /** The program or package that owns it, or the folder for a loose spec. */
  readonly owner: string;
}

export interface SpecScan {
  readonly specs: readonly SpecFile[];
  /** Files that contain the version key but are not specs (not JSON, or no top-level `name`). */
  readonly rejected: readonly string[];
}

/**
 * Where CLI specs are searched for: the three trees that hold code (see the
 * repository's project structure: `code/programs`, `code/packages`,
 * `code/specs`).  Not every JSON file: about 96% of the repository's JSON files
 * (217,000 of 227,000) are the human-language corpus under `code/learning`,
 * none of them a CLI spec, and reading them all made one scan cost a minute on
 * a busy CI runner.  The docs test still greps the *whole* repository and
 * requires the same count, so a spec added anywhere else fails the build
 * instead of silently going uncounted.
 */
export const SPEC_PATHSPECS: readonly string[] = ["code/programs/**/*.json", "code/packages/**/*.json", "code/specs/**/*.json"];

export function findSpecs(io: RepoIo): SpecScan {
  const specs: SpecFile[] = [];
  const rejected: string[] = [];
  for (const path of io.grep('"cli_builder_spec_version"', SPEC_PATHSPECS, false)) {
    let parsed: unknown;
    try { parsed = JSON.parse(io.read(path)); } catch { rejected.push(path); continue; }
    const top = parsed as Record<string, unknown> | null;
    if (typeof top !== "object" || top === null || Array.isArray(top)
      || typeof top.cli_builder_spec_version !== "string" || typeof top.name !== "string") {
      rejected.push(path);
      continue;
    }
    const located = locate(path);
    const loose = /^code\/(programs|specs)\/[^/]+\.json$/.exec(path);
    specs.push({
      path,
      name: top.name,
      language: located === null ? "shared" : located.language,
      owner: located === null ? (loose === null ? posix.dirname(path) : `code/${loose[1]}`) : located.name,
    });
  }
  specs.sort((a, b) => a.language.localeCompare(b.language) || a.owner.localeCompare(b.owner) || a.path.localeCompare(b.path));
  return { specs, rejected };
}

/** The numbers the CLI Builder docs print; computed, never typed. */
export function usageCounts(dependents: readonly Dependent[], scan: SpecScan): { dependents: number; programs: number; packages: number; languages: number; specs: number } {
  return {
    dependents: dependents.length,
    programs: dependents.filter(d => d.kind === "program").length,
    packages: dependents.filter(d => d.kind === "package").length,
    languages: new Set(dependents.map(d => d.language)).size,
    specs: scan.specs.length,
  };
}

export const cliBuilderUsage: Generator = ({ io }) => {
  const dependents = findDependents(io);
  const scan = findSpecs(io);
  const counts = usageCounts(dependents, scan);
  const page = new Page();

  page.heading(2, "at-a-glance", "At a glance");
  page.raw(`<p>${counts.dependents} projects (${counts.programs} programs and ${counts.packages} packages) in ${counts.languages} languages depend on CLI Builder, and ${counts.specs} JSON files in the repository are CLI Builder specs. Both numbers were computed from the repository when this page was built; nothing here is typed by hand.</p>`);
  const languages = [...new Set([...dependents.map(d => d.language), ...scan.specs.map(s => s.language)])].sort();
  page.raw(table(
    ["Language", "Programs", "Packages", "Spec files"],
    [
      ...languages.map(language => [
        html(languageName(language)),
        String(dependents.filter(d => d.language === language && d.kind === "program").length),
        String(dependents.filter(d => d.language === language && d.kind === "package").length),
        String(scan.specs.filter(s => s.language === language).length),
      ]),
      ["<strong>All</strong>", String(counts.programs), String(counts.packages), String(counts.specs)],
    ],
    "Usage by language",
  ));

  page.heading(2, "depends-on-cli-builder", "Programs and packages that depend on CLI Builder");
  page.raw(`<p>Found by searching every manifest type for a real dependency line (<code>package.json</code>, <code>Cargo.toml</code>, <code>go.mod</code>, <code>pyproject.toml</code>, gemspecs and Gemfiles, <code>mix.exs</code>, <code>.csproj</code> and <code>.fsproj</code>, <code>pubspec.yaml</code>, Gradle, <code>Package.swift</code>, <code>.cabal</code>, <code>cpanfile</code>, rockspecs). CLI Builder's own lanes are left out. Each name links to the project's source; the manifest that declares the dependency follows.</p>`);
  for (const language of [...new Set(dependents.map(d => d.language))]) {
    const rows = dependents.filter(d => d.language === language);
    page.heading(3, `uses-${language}`, languageName(language), ` <span class="muted">(${rows.length})</span>`);
    page.raw(`<ul class="plain">${rows.map(d => `<li>${link(d.dir, d.name)} <span class="muted">${d.kind}, via</span> ${d.manifests.map(m => link(m, posix.basename(m))).join(", ")}</li>`).join("")}</ul>`);
  }

  page.heading(2, "spec-files", "CLI spec files");
  page.raw(`<p>A file counts as a CLI spec when it is JSON and its top-level object has a string <code>cli_builder_spec_version</code> and a string <code>name</code>, the identifying fields of the format (see the spec format reference). Of the files that contain the version key, ${scan.rejected.length} ${scan.rejected.length === 1 ? "is" : "are"} not counted because ${scan.rejected.length === 1 ? "it does" : "they do"} not have that shape.</p>`);
  for (const language of [...new Set(scan.specs.map(s => s.language))]) {
    const rows = scan.specs.filter(s => s.language === language);
    const owners = [...new Set(rows.map(s => s.owner))];
    page.heading(3, `specs-${language}`, language === "shared" ? "Shared specs (no language folder)" : languageName(language), ` <span class="muted">(${rows.length} ${rows.length === 1 ? "file" : "files"}, ${owners.length} ${owners.length === 1 ? "owner" : "owners"})</span>`);
    page.raw(`<details class="spec-list"><summary>Show the ${rows.length} ${rows.length === 1 ? "file" : "files"}</summary>${owners.map(owner => {
      const mine = rows.filter(s => s.owner === owner);
      return `<p class="specs"><strong>${html(owner)}</strong> ${mine.map(s => `<a href="${attr(githubUrl(s.path))}">${html(posix.basename(s.path))}</a>`).join(" ")}</p>`;
    }).join("")}</details>`);
  }
  return page.done();
};

// ─── Built with Forme ───────────────────────────────────────────────────

/** The first sentence of a package README: the first prose paragraph after the title. */
export function firstSentence(readme: string): string {
  const lines = readme.split("\n");
  let i = lines.findIndex(line => /^# /.test(line)) + 1;
  const paragraph: string[] = [];
  let fenced = false;
  for (; i < lines.length; i += 1) {
    const line = lines[i]!;
    if (/^```/.test(line)) { fenced = !fenced; continue; }
    if (fenced) continue;
    const text = line.replace(/^>\s?/, "").trim();
    const skip = text === "" || /^(?:#|\||!\[|\[!\[|[-*]\s|\d+\.\s|<)/.test(text);
    if (skip) {
      if (paragraph.length > 0) break;
      continue;
    }
    paragraph.push(text);
  }
  const prose = paragraph.join(" ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
  // The first sentence ends at the first full stop followed by a space or the end, but not inside "e.g.".
  const match = /^(.*?[.!?])(?=\s|$)/.exec(prose.replace(/\b(e\.g|i\.e|vs)\./g, m => m.replaceAll(".", "\u0001")));
  return (match === null ? prose : match[1]!).replaceAll("\u0001", ".");
}

/** Sites: directories of `code/sites` that hold a Forme config. */
export interface SiteInfo {
  readonly dir: string;
  readonly name: string;
  readonly description: string;
  readonly routeTemplates: readonly string[];
  readonly owner: string | null;
}

export function findSites(io: RepoIo): SiteInfo[] {
  const names = new Set<string>();
  for (const path of io.files()) {
    const match = /^code\/sites\/([^/]+)\/forme\.config\.ts$/.exec(path);
    if (match !== null) names.add(match[1]!);
  }
  return [...names].sort().map(name => {
    const dir = `code/sites/${name}`;
    const config = io.read(`${dir}/forme.config.ts`);
    const templates = [...new Set([...config.matchAll(/routeTemplate:\s*"([^"]+)"/g)].map(m => m[1]!))].sort();
    let description = "";
    try { description = (JSON.parse(io.read(`${dir}/package.json`)) as { description?: string }).description ?? ""; } catch { /* a site without package.json has no description */ }
    let owner: string | null = null;
    try { owner = (JSON.parse(io.read(`${dir}/deploy.github-pages.json`)) as { deploymentOwner?: string }).deploymentOwner ?? null; } catch { /* undeployed */ }
    // The owner becomes part of a link, so it must be a plain slug.  Checked
    // outside the try above on purpose: a bad value fails the build, it is not
    // "undeployed".
    if (owner !== null && !/^[a-z0-9-]+$/.test(owner)) throw new Error(`${dir}/deploy.github-pages.json: deploymentOwner must match [a-z0-9-]+`);
    return { dir, name, description, routeTemplates: templates, owner };
  });
}

export interface FormePackage {
  readonly name: string;
  readonly dir: string;
  readonly role: string;
}

export function findFormePackages(io: RepoIo): FormePackage[] {
  const out: FormePackage[] = [];
  for (const path of io.files()) {
    const match = /^(code\/packages\/typescript\/(forme-[^/]+))\/README\.md$/.exec(path);
    if (match === null) continue;
    out.push({ name: match[2]!, dir: match[1]!, role: firstSentence(io.read(path)) });
  }
  return out.sort((a, b) => a.name.localeCompare(b.name));
}

/** `\`code\``-style spans in a role sentence become `<code>`; everything else is escaped. */
function inlineCode(text: string): string {
  return html(text).replace(/`([^`]+)`/g, "<code>$1</code>");
}

/**
 * The shape of a route, with product and docs-page slugs generalised, so the
 * "this site" table says `/products/<product>/docs/<page>/` once with a count
 * rather than listing a hundred routes.
 */
export function routePattern(route: string): string {
  const parts = route.replace(/^\//, "").replace(/\/index\.html$/, "").split("/");
  const named = new Set(["wayback", "build-report", "build-report.json", "packages", "package-index"]);
  // The package pages are generated, one per package name: group them like the product pages.
  if (parts[0] === "products" && parts[1] === "packages" && parts.length === 3) parts[2] = "<package>";
  if (parts[0] === "products" && parts[1] === "package-index" && parts.length === 3) parts[2] = "<letter>";
  if (parts[0] === "products" && parts.length >= 2 && !named.has(parts[1]!)) {
    parts[1] = "<product>";
    if (parts[2] === "docs" && parts.length === 4) parts[3] = "<page>";
  }
  return `/${parts.join("/")}${route.endsWith(".json") ? "" : "/"}`.replace("//", "/");
}

export const formeBuiltWith: Generator = ({ io, inventory }) => {
  const sites = findSites(io);
  const packages = findFormePackages(io);
  const page = new Page();

  page.heading(2, "sites", "Sites built with Forme");
  page.raw(`<p>${sites.length} sites under <code>code/sites</code> have a <code>forme.config.ts</code>. Each is a Forme pipeline: sources go in, the stages run in a checked order, and a folder of static files comes out. The route templates are read from each site's config.</p>`);
  page.raw(table(
    ["Site", "What it is", "Route template", "Live"],
    sites.map(site => {
      const templates = site.routeTemplates.length === 0 ? "none" : site.routeTemplates.map(t => `<code>${html(t)}</code>`).join(", ");
      const live = site.owner === null ? "not deployed" : `<a href="${attr(`${BASE}/${site.owner === "landing" ? "" : `${site.owner}/`}`)}">${site.owner === "landing" ? "front page" : html(site.owner)}</a>`;
      return [link(site.dir, site.name), html(site.description), templates, live];
    }),
    "Sites built with Forme",
  ));

  const own = inventory.routes.length;
  page.heading(2, "this-site", "This site, route by route");
  page.raw(`<p>The products site you are reading publishes ${own} routes (listed with the sha256 of every page in the <a href="${BASE}/products/build-report/">live build report</a>; the same data as <a href="${BASE}/products/build-report.json">JSON</a>). It is checked after every build for byte-identical rebuilds, a script-free page set and a link checker over every internal link.</p>`);
  const groups = new Map<string, number>();
  for (const route of inventory.routes) {
    const pattern = routePattern(route);
    groups.set(pattern, (groups.get(pattern) ?? 0) + 1);
  }
  page.raw(table(
    ["Route pattern", "Pages"],
    [...groups].sort((a, b) => a[0].localeCompare(b[0])).map(([pattern, count]) => [`<code>${html(pattern)}</code>`, String(count)]),
    "Routes of the products site",
  ));

  page.heading(2, "these-docs", "These documentation sites");
  page.raw(`<p>Each docs site is rendered by this site's Forme render stage from Markdown that lives in the repository; a product's <code>.product</code> file lists the pages.</p>`);
  page.raw(`<ul class="plain">${inventory.docs.map(d => `<li><a href="${BASE}/products/${attr(d.product)}/docs/">${html(d.name)} documentation</a> <span class="muted">(${d.pages.length} pages)</span></li>`).join("")}</ul>`);

  page.heading(2, "packages", "Forme packages");
  page.raw(`<p>${packages.length} packages under <code>code/packages/typescript</code> are named <code>forme-*</code>. The role is the first sentence of each package's README.</p>`);
  page.raw(table(
    ["Package", "Role"],
    packages.map(p => [link(p.dir, p.name), inlineCode(p.role)]),
    "Forme packages",
  ));
  return page.done();
};

export const GENERATORS: Readonly<Record<string, Generator>> = {
  "cli-builder-usage": cliBuilderUsage,
  "forme-built-with": formeBuiltWith,
};

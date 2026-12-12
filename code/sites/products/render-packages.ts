/**
 * render-packages.ts — the package pages and their index (PF-020b, PF-020c).
 *
 *   /products/packages/                  the index: what is computed, the ledger, letters, product lines
 *   /products/package-index/<letter>/    every package starting with that letter (a-z, 0-9)
 *   /products/packages/<name>/           one page per package name
 *
 * The letter lists live on their own pages because page bytes drive Lighthouse
 * (the wayback gate-level zoo was split off for the same reason).
 *
 * Page anatomy, each a labelled region:
 *
 *   hero         the name, the first README paragraph, the rung and the pending count
 *   use          install (per lane: registry, from source, dependency shape) and the README's usage
 *   lanes        the floor checks per lane (VER31 section 5), then what is not computed yet
 *   ladder       the claim-ladder rung from the assurance report, or "not on the ladder yet"
 *   pending      unmet checks, undocumented sections, backlog rows, missing host lanes
 *   docs         limitations, docs/*.md, specs
 *   lego         built from, used by, and the products that name it
 *
 * Honesty.  A page states a check or a rung only as the data file records it;
 * the data file only records what portfolio_packages.py computed.  Text that
 * comes from a package (README sections, doc titles, backlog rows) is escaped
 * or goes through the docs renderer, which drops raw HTML, rewrites links to
 * GitHub and refuses unsafe schemes.  Rendering is a pure function of the data.
 */

import { BASE, REPO_URL, SITE_ORIGIN, attr, document, html, preOpen } from "./site-shell.ts";
import { parseSource, renderBlocks } from "./docs-markdown.ts";
import { LINES, lineId, type ProductModel } from "./model.ts";
import {
  MET, NOT_MET, NOT_YET, PENDING_CHECKS, STATIC_CHECKS,
  laneLabel, missingSections, packageRung, pendingCount, unmetChecks,
  type Lane, type PackageEntry, type PackagesIndex, type Section,
} from "./packages-model.ts";

export const PACKAGES_ROUTE = "products/packages";
export const LETTERS_ROUTE = "products/package-index";

export interface PackagePage {
  readonly route: string;
  readonly html: string;
  readonly title: string;
  readonly description: string;
  readonly canonicalUrl: string;
}

export const packageHref = (slug: string): string => `${BASE}/${PACKAGES_ROUTE}/${slug}/`;
const letterHref = (letter: string): string => `${BASE}/${LETTERS_ROUTE}/${letter}/`;

/**
 * Forme's emitter refuses any page containing the literal text `forme-asset:` (its
 * placeholder for an asset reference), and the README of a Forme package quotes it.
 * The colon becomes a character reference, which renders the same.
 */
export function neutralise(page: string): string {
  return page.replaceAll("forme-asset:", "forme-asset&#58;");
}

/** Which letter page lists a package: its first character, or `0-9`. */
export function letterOf(slug: string): string {
  return /^[a-z]/.test(slug) ? slug[0]! : "0-9";
}

/** Every route this module publishes, for the site inventory. */
export function packageRoutes(index: PackagesIndex): string[] {
  const letters = new Set(index.data.packages.map(pkg => letterOf(pkg.slug)));
  return [
    `/${PACKAGES_ROUTE}/index.html`,
    ...[...letters].map(letter => `/${LETTERS_ROUTE}/${letter}/index.html`),
    ...index.data.packages.map(pkg => `/${PACKAGES_ROUTE}/${pkg.slug}/index.html`),
  ];
}

const n = (value: number): string => value.toLocaleString("en-US");
const plural = (count: number, one: string, many = `${one}s`): string => `${n(count)} ${count === 1 ? one : many}`;
const STATE_TEXT = ["met", "not met", "not yet"] as const;
const STATE_CLASS = ["ok", "no", "nc"] as const;

// ─── Markdown from a package's README ───────────────────────────────────

/** Render one README section through the docs renderer (links rewritten, raw HTML dropped). */
export function renderSection(section: Section, sourcePath: string): string {
  // One unrenderable README must not fail the whole site build: fall back to
  // the section's text, escaped, rather than letting the error escape.
  let body: string;
  try {
    const document_ = parseSource(sourcePath, section.md);
    body = renderBlocks(document_.children, { sourcePath, pages: new Map() });
  } catch {
    body = `<p>${html(section.md.replace(/[>#*_`\[\]]/g, " ").replace(/\s+/g, " ").trim())}</p>`;
  }
  const note = section.truncated ? `<p class="muted">Shortened here. The rest is in the <a href="${REPO_URL}/blob/main/${attr(sourcePath)}">README</a>.</p>` : "";
  return `<div class="readme">${body}</div>${note}`;
}

function readmePath(pkg: PackageEntry): string | null {
  return pkg.whatFrom === null ? null : `code/packages/${pkg.whatFrom}/README.md`;
}

// ─── the install section (PF-020c) ──────────────────────────────────────

/**
 * The registry command for a published lane.  Templates per ecosystem; a lane
 * with no template, or with no recorded publication, shows no command.  The
 * command comes from the recorded name and version, never typed per package.
 */
export function registryCommand(lane: Lane): string | null {
  if (lane.registry === undefined || lane.manifestName === undefined) return null;
  const name = lane.manifestName;
  const version = lane.registry.version;
  switch (lane.lane) {
    case "rust": return `cargo add ${name}@${version}`;
    case "typescript": return `npm install ${name}@${version}`;
    case "python": return `pip install ${name}==${version}`;
    case "ruby": return `gem install ${name} -v ${version}`;
    case "go": return `go get ${name}@v${version}`;
    case "elixir": return `{:${name}, "~> ${version}"}`;
    case "dart": return `dart pub add ${name}:${version}`;
    case "csharp": case "fsharp": return `dotnet add package ${name} --version ${version}`;
    case "haskell": return `cabal install ${name}-${version}`;
    case "lua": return `luarocks install ${name} ${version}`;
    case "perl": return `cpanm ${name}`;
    case "ocaml": return `opam install ${name}.${version}`;
    default: return null;
  }
}

/** Links to package pages that exist; the site's link checker refuses relative links, so these are root-relative. */
function depLinks(slugs: readonly string[], index: PackagesIndex, limit: number): string {
  if (slugs.length === 0) return "";
  const shown = slugs.slice(0, limit).map(slug => index.bySlug.has(slug) ? `<a href="${packageHref(slug)}">${html(slug)}</a>` : html(slug));
  const more = slugs.length > limit ? ` and ${n(slugs.length - limit)} more` : "";
  return shown.join(", ") + more;
}

/** "Self-contained" or what a lane needs, in words. */
function shape(lane: Lane, index: PackagesIndex): string {
  if (lane.manifestProblem !== undefined) return `<span class="muted">not computed yet (${html(lane.manifestProblem)})</span>`;
  const parts: string[] = [];
  if ((lane.thirdParty ?? []).length > 0) parts.push(`third-party: ${html(lane.thirdParty!.slice(0, 4).join(", "))}${lane.thirdParty!.length > 4 ? ` and ${lane.thirdParty!.length - 4} more` : ""}`);
  if ((lane.local ?? []).length > 0) parts.push(`needs ${depLinks(lane.local!, index, 4)}`);
  if ((lane.unresolvedLocal ?? []).length > 0) parts.push(`in-repo but no directory in this lane: ${html(lane.unresolvedLocal!.slice(0, 3).join(", "))}`);
  return parts.length === 0 ? "self-contained" : parts.join("; ");
}

function installSection(pkg: PackageEntry, index: PackagesIndex): string {
  const published = pkg.lanes.filter(lane => lane.registry !== undefined);
  const registry = published.length === 0
    ? `<p><strong>Not published yet.</strong> No lane is recorded as published to a registry, so there is no registry command.</p>`
    : `<ul>${published.map(lane => {
      const command = registryCommand(lane);
      const link = `<a href="${attr(lane.registry!.url)}">${html(lane.lane)} registry page</a>`;
      const provenance = lane.registry!.provenance === undefined ? "" : ` <a href="${attr(lane.registry!.provenance)}">provenance</a>`;
      return `<li>${link}${provenance}${command === null ? "" : `${preOpen(`${lane.lane} install command`)}<code>${html(command)}</code></pre>`}</li>`;
    }).join("")}</ul>`;
  const blockers = published.length === 0 ? `<p class="muted">Publishing waits on the floor checks below.</p>` : "";
  // Lanes with the same dependency order and shape share one row, so a package with fifteen
  // identical lanes does not repeat the same list fifteen times.
  const groups = new Map<string, { paths: string[]; order: string; shape: string }>();
  for (const lane of pkg.lanes) {
    const deps = lane.fromSource ?? [];
    const order = deps.length === 0
      ? "none"
      : `${depLinks(deps.map(dep => dep.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "")), index, 12)}${lane.cycle === true ? " (a dependency cycle was cut)" : ""}`;
    const shapeHtml = shape(lane, index);
    const key = `${order}\u0000${shapeHtml}`;
    const group = groups.get(key) ?? { paths: [], order, shape: shapeHtml };
    group.paths.push(`<code>${html(lane.lane)}/${html(lane.dir)}</code>`);
    groups.set(key, group);
  }
  const rows = [...groups.values()].map(group => `<tr><th scope="row">${group.paths.join(", ")}</th><td>${group.order}</td><td>${group.shape}</td></tr>`).join("");
  const table = `<div class="table-wrap" role="region" aria-label="Use from source, per lane" tabindex="0"><table><caption>Use from source: paths under code/packages/, local dependencies leaf to root</caption>
      <thead><tr><th scope="col">Path</th><th scope="col">Local dependencies, leaf to root</th><th scope="col">Dependency shape</th></tr></thead>
      <tbody>${rows}</tbody></table></div>`;
  const readmeInstall = pkg.install === undefined
    ? `<p class="empty">No <code>## Install</code> section in the README: not documented yet.</p>`
    : `<h4>From the README</h4>${renderSection(pkg.install, readmePath(pkg)!)}`;
  return `<h3>Install</h3>${registry}${blockers}<h3>Use from source</h3>${table}${readmeInstall}`;
}

// ─── the lane and floor-check table ─────────────────────────────────────

function floorTable(pkg: PackageEntry): string {
  const head = STATIC_CHECKS.map(check => `<th scope="col">${html(check.short)}</th>`).join("");
  // Lanes with the same result on every check share one row (a package with fifteen similar
  // lanes would otherwise print fifteen identical rows).
  const groups = new Map<string, { lanes: string[]; cells: string }>();
  for (const lane of pkg.lanes) {
    const states = STATIC_CHECKS.map(check => lane.floor[check.id]?.[0] ?? NOT_YET);
    const key = states.join("");
    const group = groups.get(key) ?? { lanes: [], cells: states.map(state => `<td class="${STATE_CLASS[state]}">${STATE_TEXT[state]}</td>`).join("") };
    group.lanes.push(laneLabel(lane, pkg.slug));
    groups.set(key, group);
  }
  const rows = [...groups.values()].map(group => `<tr><th scope="row">${html(group.lanes.join(", "))}</th>${group.cells}</tr>`).join("");
  return `<p>Each cell is <strong>met</strong>, <strong>not met</strong> or <strong>not yet</strong> (not computed yet), computed from that lane's files; lanes with the same results share a row. The checks are explained on the <a href="${BASE}/${PACKAGES_ROUTE}/#ledger">packages page</a>. F1 to F3, F11 and F12 are not computed yet in any lane: no CI job records them.</p>
    <div class="table-wrap" role="region" aria-label="Floor checks per lane" tabindex="0"><table><caption>VER31 floor checks per lane</caption>
      <thead><tr><th scope="col">Lanes</th>${head}</tr></thead>
      <tbody>${rows}</tbody></table></div>`;
}

// ─── the claim ladder ───────────────────────────────────────────────────

const RUNG_MEANING: Readonly<Record<string, string>> = {
  tested: "Behaviour checked on chosen, generated and fuzzed inputs. Nothing about inputs that were not run.",
  checked: "A certificate covers every input, but the result still rests on our own unverified tools or an unsigned statement.",
  proved: "Certificate-checked for all inputs; only baseline assumptions remain.",
};

function rungMeaning(tier: string): string {
  const bounded = /^bounded\((\d+)\)$/.exec(tier);
  if (bounded !== null) return `A checked certificate for every input up to size ${bounded[1]}. Nothing above that size.`;
  return RUNG_MEANING[tier] ?? "See VER31 section 4.";
}

function ladderSection(pkg: PackageEntry): string {
  const rows = pkg.lanes.filter(lane => lane.rung !== undefined);
  if (rows.length === 0) {
    return `<p><strong>Not on the ladder yet.</strong> No lane has an <code>assurance_report.json</code>, so no rung is computed or implied.</p>`;
  }
  const own = packageRung(pkg);
  const items = rows.map(lane => {
    const rung = lane.rung!;
    const label = html(laneLabel(lane, pkg.slug));
    if (rung.tier === null || rung.tier === undefined) {
      return `<li><strong>${label}</strong>: no rung. ${html(rung.why ?? "The report does not put this lane on the ladder.")}</li>`;
    }
    const via = rung.lane === true ? " (a lane: every claim of the parent report is at most tested)" : "";
    return `<li><strong>${label}</strong>: <span class="badge evidence-badge">${html(rung.tier)}</span>${via} ${html(rungMeaning(rung.tier))}</li>`;
  }).join("");
  const report = own?.rung.report ?? rows[0]!.rung!.report ?? null;
  const verdict = own?.rung.verdict ?? rows[0]!.rung!.verdict ?? null;
  const verdictText = verdict === null || verdict === undefined ? "" : ` The report's verdict is <code>${html(verdict)}</code>, which is not a release: the gate publishes at the floor tier only.`;
  const reportLink = report === null ? "" : ` <a href="${REPO_URL}/blob/main/${attr(report)}">The report</a> is the file the release gate reads.`;
  return `<p>The rung is the weakest claim's rung, computed by the release gate's own functions from the assurance report (VER31 section 4), with no statement sign-off.${verdictText}${reportLink}</p><ul>${items}</ul>`;
}

// ─── pending ────────────────────────────────────────────────────────────

function pendingSection(pkg: PackageEntry, index: PackagesIndex): string {
  const details = index.data.details;
  const unmet = unmetChecks(pkg, details);
  const names = new Map(STATIC_CHECKS.map(check => [check.id, check.name]));
  const parts: string[] = [];
  parts.push(unmet.length === 0
    ? `<p>No floor check is <strong>not met</strong> in any lane (some may be not computed yet).</p>`
    : `<h3>Floor checks not met</h3><ul>${unmet.map(item =>
      `<li><strong>${html(item.check)}</strong> ${html(names.get(item.check) ?? "")}: ${html(item.detail)}. <span class="muted">${item.lanes.length === pkg.lanes.length && pkg.lanes.length > 2 ? `all ${pkg.lanes.length} lanes` : html(item.lanes.join(", "))}</span></li>`).join("")}</ul>`);
  const docs = missingSections(pkg);
  const sectionNames: Record<string, string> = { install: "Install", usage: "Usage", limitations: "Limitations" };
  if (docs.length > 0 || pkg.what === "") {
    parts.push(`<h3>Not documented yet</h3><ul>${pkg.what === "" ? "<li>A first paragraph in the README</li>" : ""}${docs.map(name => `<li>A <code>## ${sectionNames[name]}</code> section in the README</li>`).join("")}</ul>`);
  }
  if (pkg.backlog.length > 0) {
    const more = pkg.backlogTotal > pkg.backlog.length ? `<li class="muted">and ${n(pkg.backlogTotal - pkg.backlog.length)} more rows in the backlog files.</li>` : "";
    parts.push(`<h3>Open backlog rows that name this package</h3><ul class="recent">${pkg.backlog.map(row =>
      `<li><a href="${REPO_URL}/blob/main/${attr(row.file)}#L${attr(row.line)}"><code>${html(row.id)}</code></a> ${html(row.text)}</li>`).join("")}${more}</ul>`);
  }
  if (pkg.missingLanes.length > 0) {
    parts.push(`<h3>Missing host lanes</h3><p>${pkg.missingLanes.map(lane => `no ${html(lane)} implementation`).join("; ")}.</p>`);
  }
  return parts.join("");
}

// ─── the page ───────────────────────────────────────────────────────────

function productLinks(slug: string, index: PackagesIndex, models: ReadonlyMap<string, ProductModel>): string {
  const products = index.products.get(slug) ?? [];
  if (products.length === 0) return `<p><strong>Products:</strong> no product page names this package yet.</p>`;
  return `<p><strong>Products:</strong></p><ul class="pkgs">${products.map(product => `<li><a href="${BASE}/products/${attr(product)}/">${html(models.get(product)?.name ?? product)}</a></li>`).join("")}</ul>`;
}

function section(id: string, title: string, body: string): string {
  return `<section aria-labelledby="${id}"><h2 id="${id}">${html(title)}</h2>${body}</section>`;
}

function legoLinks(label: string, slugs: readonly string[]): string {
  if (slugs.length === 0) return `<p><strong>${label}:</strong> no in-repo package.</p>`;
  return `<p><strong>${label}:</strong></p><ul class="pkgs">${slugs.map(slug => `<li><a href="${packageHref(slug)}">${html(slug)}</a></li>`).join("")}</ul>`;
}

export function renderPackagePage(pkg: PackageEntry, index: PackagesIndex, css: string, models: ReadonlyMap<string, ProductModel>): PackagePage {
  const details = index.data.details;
  const own = packageRung(pkg);
  const rungBadge = own !== null && own.rung.tier !== null && own.rung.tier !== undefined
    ? `<li class="badge status status-ready"><span class="sr-only">Claim-ladder rung: </span>${html(own.rung.tier)}</li>`
    : `<li class="badge evidence-badge">Not on the ladder yet</li>`;
  const pending = pendingCount(pkg, details);
  const sections: string[] = [];

  const whatFrom = readmePath(pkg);
  sections.push(section("what", "What it is", pkg.what === ""
    ? `<p class="empty">Not documented yet. The README has no opening paragraph.</p>`
    : `<p>${html(pkg.what)}</p><p class="muted">From the <a href="${REPO_URL}/blob/main/${attr(whatFrom!)}">${html(pkg.whatFrom!.split("/")[0]!)} README</a>.</p>`));
  sections.push(section("use", "Use it", installSection(pkg, index)
    + `<h3>Usage</h3>${pkg.usage === undefined
      ? `<p class="empty">No <code>## Usage</code> section in the README: not documented yet.</p>`
      : renderSection(pkg.usage, whatFrom!)}`));
  sections.push(section("lanes", "Lanes and floor checks", floorTable(pkg)));
  sections.push(section("ladder", "Claim ladder", ladderSection(pkg)));
  sections.push(section("pending", "What is pending", pendingSection(pkg, index)));
  const docParts: string[] = [];
  docParts.push(`<h3>Limitations</h3>${pkg.limitations === undefined
    ? `<p class="empty">No <code>## Limitations</code> section in the README: not documented yet.</p>`
    : renderSection(pkg.limitations, whatFrom!)}`);
  if (pkg.docs.length > 0) {
    docParts.push(`<h3>docs/</h3><ul class="plain">${pkg.docs.map(doc =>
      `<li><a href="${REPO_URL}/blob/main/${attr(doc.path)}">${html(doc.title)}</a>${doc.summary === "" ? "" : `<span class="muted"> ${html(doc.summary)}</span>`}</li>`).join("")}</ul>`);
  }
  if (pkg.specs.length > 0) {
    docParts.push(`<h3>Specs</h3><ul class="plain">${pkg.specs.map(spec => `<li><a href="${REPO_URL}/blob/main/${attr(spec)}"><code>${html(spec.replace(/^code\/specs\//, ""))}</code></a></li>`).join("")}</ul>`);
  }
  sections.push(section("docs", "Limitations, docs and specs", docParts.join("")));
  const builtFrom = index.builtFrom.get(pkg.slug) ?? [];
  const usedBy = index.usedBy.get(pkg.slug) ?? [];
  sections.push(section("lego", "Built from and used by", `${legoLinks("Built from", builtFrom)}${legoLinks("Used by", usedBy)}${productLinks(pkg.slug, index, models)}`));

  const body = `<main id="main">
    <article>
    <header class="hero"><p class="crumb"><a href="${BASE}/products/">Products</a> / <a href="${BASE}/${PACKAGES_ROUTE}/">Packages</a> / ${html(pkg.slug)}</p>
    <h1>${html(pkg.slug)}</h1>
    <ul class="badges" aria-label="Rung and pending items">${rungBadge}<li class="badge evidence-badge">${plural(pkg.lanes.length, "lane directory", "lane directories")}</li><li class="badge evidence-badge">${plural(pending, "pending item")}</li></ul></header>
    ${sections.join("\n    ")}
    <p class="asof">Generated from the repository at <code>${html(index.data.commit.slice(0, 11))}</code>, ${html(index.data.commitDate)}; nothing here is written by hand.</p>
    </article>
  </main>`;
  const description = (pkg.what === "" ? `Package ${pkg.slug}: ${plural(pkg.lanes.length, "lane directory", "lane directories")} in the Coding Adventures repository.` : pkg.what).slice(0, 300);
  return {
    route: `/${PACKAGES_ROUTE}/${pkg.slug}/index.html`,
    html: neutralise(document({ title: `${pkg.slug} · Coding Adventures packages`, description, canonical: `${SITE_ORIGIN}${packageHref(pkg.slug)}`, css, body, social: false })),
    title: `${pkg.slug} package`,
    description,
    canonicalUrl: `${SITE_ORIGIN}${packageHref(pkg.slug)}`,
  };
}

// ─── the index and the letter pages ─────────────────────────────────────

/** Counts of each state per check over every lane directory. */
export function ledger(index: PackagesIndex): { id: string; name: string; counts: [number, number, number] }[] {
  const rows = STATIC_CHECKS.map(check => ({ id: check.id, name: check.name, counts: [0, 0, 0] as [number, number, number] }));
  for (const pkg of index.data.packages) {
    for (const lane of pkg.lanes) {
      for (const row of rows) row.counts[lane.floor[row.id]?.[0] ?? NOT_YET] += 1;
    }
  }
  return rows;
}

/** Package count per rung (own report) and per lane rung, for the index summary. */
function rungSummary(index: PackagesIndex): { onLadder: number; tiers: [string, number][] } {
  const tiers = new Map<string, number>();
  let onLadder = 0;
  for (const pkg of index.data.packages) {
    const own = packageRung(pkg);
    if (own === null) continue;
    onLadder += 1;
    const tier = own.rung.tier ?? "no rung computed";
    tiers.set(tier, (tiers.get(tier) ?? 0) + 1);
  }
  return { onLadder, tiers: [...tiers].sort((a, b) => a[0].localeCompare(b[0])) };
}

export function renderPackageIndex(index: PackagesIndex, models: readonly ProductModel[], css: string, scopeNote: string | null): PackagePage {
  const data = index.data;
  const lanes = data.packages.reduce((total, pkg) => total + pkg.lanes.length, 0);
  const f9 = ledger(index).find(row => row.id === "F9")!;
  const licence = data.rootLicence
    ? `<p class="callout"><strong>Licence:</strong> the repository has a LICENSE file at its root. F9 is still per package: ${n(f9.counts[MET])} of ${n(lanes)} lane directories meet it.</p>`
    : `<p class="callout"><strong>Licence: not chosen yet.</strong> The repository has no LICENSE file at its root. F9 needs the manifest to say MIT and a LICENSE file inside the package, so it is not met in ${n(f9.counts[NOT_MET])} of ${n(lanes)} lane directories; the ${n(f9.counts[MET])} that carry their own MIT LICENSE and a matching manifest meet it, and ${n(f9.counts[NOT_YET])} cannot be checked yet.</p>`;
  const rows = ledger(index).map(row => `<tr><th scope="row">${html(row.id)} <span class="muted">${html(row.name)}</span></th><td>${n(row.counts[MET])}</td><td>${n(row.counts[NOT_MET])}</td><td>${n(row.counts[NOT_YET])}</td></tr>`).join("")
    + PENDING_CHECKS.map(check => `<tr><th scope="row">${html(check.id)} <span class="muted">${html(check.name)}</span></th><td>0</td><td>0</td><td>${n(lanes)}</td></tr>`).join("");
  const rungs = rungSummary(index);
  const rungText = rungs.onLadder === 0
    ? "No package has an assurance report, so none is on the claim ladder."
    : `${n(rungs.onLadder)} ${rungs.onLadder === 1 ? "package has" : "packages have"} an assurance report and a rung (${rungs.tiers.map(([tier, count]) => `${html(tier)}: ${n(count)}`).join(", ")}). Every other package is not on the ladder yet; no rung is implied for it.`;
  const letters = [...new Set(data.packages.map(pkg => letterOf(pkg.slug)))].sort();
  const letterNav = `<nav class="toc" aria-label="Packages by first letter"><ol>${letters.map(letter =>
    `<li><a href="${letterHref(letter)}">${html(letter)}</a> <span class="muted">${n(data.packages.filter(pkg => letterOf(pkg.slug) === letter).length)}</span></li>`).join("")}</ol></nav>`;
  const lines = LINES.map(line => {
    const items = models.filter(model => model.line === line.name).map(model => {
      const count = [...index.products].filter(([, products]) => products.includes(model.slug)).length;
      return count === 0 ? "" : `<li><a href="${BASE}/products/${attr(model.slug)}/">${html(model.name)}</a> <span class="muted">${plural(count, "package")}</span></li>`;
    }).join("");
    return items === "" ? "" : `<h3 id="line-${lineId(line.name)}">${html(line.name)}</h3><ul class="plain">${items}</ul>`;
  }).join("");
  const body = `<main id="main">
    <header class="page-head"><p class="crumb"><a href="${BASE}/products/">Products</a> / Packages</p>
    <h1>Packages</h1>
    <p class="lede">One page for every package name in the repository: ${n(data.packages.length)} names in ${n(data.directories)} directories under <code>code/packages</code>, across ${n(data.hostLanes.length)} host languages. Each page is generated from the package's own README, manifests and evidence, and says what is not done yet.</p>${letterNav}</header>
    ${scopeNote === null ? "" : `<p class="callout">${html(scopeNote)}</p>`}
    ${licence}
    <section id="ledger" aria-labelledby="ledger-title"><h2 id="ledger-title">What is computed, and the result so far</h2>
    <p>Counts are lane directories (a package name with a Rust and a Python implementation has two). A check is <em>not computed yet</em> when the repository has no code that computes it: F1 to F3, F11 and F12 need a CI job that does not exist yet. The floor checks are VER31 section 5.</p>
    <div class="table-wrap" role="region" aria-label="Floor check results" tabindex="0"><table><caption>Floor check results over ${n(lanes)} lane directories</caption>
      <thead><tr><th scope="col">Check</th><th scope="col">Met</th><th scope="col">Not met</th><th scope="col">Not computed yet</th></tr></thead><tbody>${rows}</tbody></table></div>
    <p>${rungText}</p>
    <p>Nothing is published to a registry yet, so every package page says <strong>Not published yet</strong> and shows how to use the package from source.</p></section>
    <section id="lines" aria-labelledby="lines-title"><h2 id="lines-title">By product line</h2>
    <p>A package belongs to a product when the product's source paths name it. The product page lists its packages under Built from.</p>${lines}</section>
    <section id="letters" aria-labelledby="letters-title"><h2 id="letters-title">By first letter</h2>
    <p>Every package name is listed on the page for its first letter, with its product, its lane count and its rung when it has one. These are plain pages with no script, so the browser's find-in-page searches a letter at once.</p>${letterNav}</section>
  </main>`;
  const description = `One generated page for each of ${n(data.packages.length)} packages, with floor checks and claim-ladder rung computed from the repository.`;
  return {
    route: `/${PACKAGES_ROUTE}/index.html`,
    html: document({ title: "Packages · Coding Adventures products", description, canonical: `${SITE_ORIGIN}${BASE}/${PACKAGES_ROUTE}/`, css, body }),
    title: "Packages",
    description,
    canonicalUrl: `${SITE_ORIGIN}${BASE}/${PACKAGES_ROUTE}/`,
  };
}

export function renderLetterPage(letter: string, index: PackagesIndex, models: ReadonlyMap<string, ProductModel>, css: string): PackagePage {
  const items = index.data.packages.filter(pkg => letterOf(pkg.slug) === letter);
  const list = items.map(pkg => {
    const own = packageRung(pkg);
    const products = (index.products.get(pkg.slug) ?? []).map(product => html(models.get(product)?.name ?? product)).join(", ");
    const rung = own !== null && own.rung.tier !== null && own.rung.tier !== undefined ? ` · rung ${html(own.rung.tier)}` : "";
    return `<li><a href="${packageHref(pkg.slug)}">${html(pkg.slug)}</a> <span class="muted">${plural(pkg.lanes.length, "lane")}${products === "" ? "" : ` · ${products}`}${rung}</span></li>`;
  }).join("");
  const body = `<main id="main">
    <header class="page-head"><p class="crumb"><a href="${BASE}/products/">Products</a> / <a href="${BASE}/${PACKAGES_ROUTE}/">Packages</a> / ${html(letter)}</p>
    <h1>Packages: ${html(letter)}</h1>
    <p class="lede">${plural(items.length, "package")} starting with ${html(letter)}. Lanes are the host languages with a directory for the package; the product is the one whose source paths name it.</p></header>
    <section id="names" aria-labelledby="names-title"><h2 id="names-title">Names</h2><ul class="names-list">${list}</ul></section>
  </main>`;
  const description = `Packages starting with ${letter}: ${items.length} names, each with a generated page.`;
  return {
    route: `/${LETTERS_ROUTE}/${letter}/index.html`,
    html: document({ title: `Packages: ${letter} · Coding Adventures products`, description, canonical: `${SITE_ORIGIN}${letterHref(letter)}`, css, body, social: false }),
    title: `Packages: ${letter}`,
    description,
    canonicalUrl: `${SITE_ORIGIN}${letterHref(letter)}`,
  };
}

/** Every package page, the index and the letter pages, in route order. */
export function renderPackages(index: PackagesIndex, models: readonly ProductModel[], css: string, scopeNote: string | null): PackagePage[] {
  const bySlug = new Map(models.map(model => [model.slug, model]));
  const letters = [...new Set(index.data.packages.map(pkg => letterOf(pkg.slug)))].sort();
  return [
    renderPackageIndex(index, models, css, scopeNote),
    ...letters.map(letter => renderLetterPage(letter, index, bySlug, css)),
    ...index.data.packages.map(pkg => renderPackagePage(pkg, index, css, bySlug)),
  ];
}

/** The product page's package list, linked to the package pages that exist. */
export function productPackageLinks(slug: string, index: PackagesIndex): string {
  const slugs = [...index.products].filter(([, products]) => products.includes(slug)).map(([pkg]) => pkg).sort();
  if (slugs.length === 0) return "";
  return `<h3 id="packages">Packages</h3><p class="muted">${plural(slugs.length, "package")} named by this product's source paths, each with a generated page.</p><ul class="pkgs">${slugs.map(pkg => `<li><a href="${packageHref(pkg)}">${html(pkg)}</a></li>`).join("")}</ul>`;
}

/** Every string a package page copies from the repository, for the privacy deny-list. */
export function packageStrings(index: PackagesIndex): string[] {
  const out: string[] = [];
  for (const pkg of index.data.packages) {
    out.push(pkg.what, pkg.install?.md ?? "", pkg.usage?.md ?? "", pkg.limitations?.md ?? "");
    for (const doc of pkg.docs) out.push(doc.title, doc.summary);
    for (const row of pkg.backlog) out.push(row.id, row.text);
    for (const lane of pkg.lanes) out.push(lane.manifestName ?? "", ...(lane.thirdParty ?? []));
  }
  return out.filter(text => text !== "");
}

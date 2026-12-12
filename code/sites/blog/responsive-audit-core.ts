/**
 * Pure core of the PF02a responsive geometry gate.
 *
 * PF02 asks that *every* built page be accepted on mobile evidence.  This module
 * is the part of that gate that needs no browser, no filesystem and no clock:
 *
 *   inventory   a list of files        ->  one route per `*.html`, bound to the
 *                                           sha256 of its exact bytes
 *   serving     a list of paths        ->  an index from URL to file, so the
 *                                           effectful boundary can serve ONLY
 *                                           audited bytes
 *   reconcile   routes + manifest      ->  omitted / unexpected / changed pages
 *   findings    raw probe output       ->  sanitised, counted and capped records
 *   policy      one table              ->  which finding kinds block
 *   verdict     everything above       ->  PASS | FAIL | INCOMPLETE
 *   report      the verdict and facts  ->  a size-bounded JSON document
 *
 * Why it is pure: CLAUDE.md rules 16-19 say reusable code receives host
 * services (files, processes, clocks) as narrow arguments.  The only things this
 * file imports are the hash function and types; all effects live in
 * `responsive-audit.ts`.  That also makes the verdict logic - the part that must
 * never lie - cheap to test exhaustively.
 *
 * The cardinal rule of the verdict: *missing evidence is never a pass*.  A page
 * we could not audit, a manifest entry we never saw, or a state we did not run
 * keeps the verdict from being `PASS`.
 */
import { createHash } from "node:crypto";

// ---------------------------------------------------------------------------
// Constants: widths, states, bounds
// ---------------------------------------------------------------------------

/** Widths in CSS pixels, narrowest first (PF02): a layout that fails at 320 is the likeliest to fail everywhere. */
export const AUDIT_WIDTHS: readonly number[] = [320, 360, 390, 768, 1280];

/** The URL path every site is published under on GitHub Pages (a project page). */
export const SITE_BASE = "/coding-adventures/";

/** Smallest acceptable rendered font size, in CSS pixels. */
export const MIN_RENDERED_FONT_PX = 12;

export const REPORT_SCHEMA = "pf02a-responsive-report/2";

export type ThemeName = "light" | "dark";
export type OrientationName = "portrait" | "landscape";
export interface Viewport { readonly width: number; readonly height: number }
export interface AuditContext {
  readonly id: string;
  readonly theme: ThemeName;
  readonly orientation: OrientationName;
  readonly viewports: readonly Viewport[];
}
const PORTRAIT_VIEWPORTS: readonly Viewport[] = Object.freeze([
  { width: 320, height: 800 }, { width: 360, height: 800 }, { width: 390, height: 844 },
  { width: 768, height: 1024 }, { width: 1280, height: 1600 },
].map((viewport) => Object.freeze(viewport)));
const LANDSCAPE_VIEWPORTS: readonly Viewport[] = Object.freeze([
  { width: 568, height: 320 }, { width: 640, height: 360 }, { width: 844, height: 390 },
  { width: 1024, height: 768 }, { width: 1280, height: 800 },
].map((viewport) => Object.freeze(viewport)));
export const AUDIT_CONTEXTS: readonly AuditContext[] = Object.freeze([
  { id: "light-portrait", theme: "light", orientation: "portrait", viewports: PORTRAIT_VIEWPORTS },
  { id: "dark-portrait", theme: "dark", orientation: "portrait", viewports: PORTRAIT_VIEWPORTS },
  { id: "light-landscape", theme: "light", orientation: "landscape", viewports: LANDSCAPE_VIEWPORTS },
  { id: "dark-landscape", theme: "dark", orientation: "landscape", viewports: LANDSCAPE_VIEWPORTS },
].map((context) => Object.freeze(context as AuditContext)));
export const AUDIT_THEME: "mixed" = "mixed";

/**
 * PF02 states this implementation never attempts. Context states that have no
 * completed probes are added to each report's NOT_RUN list dynamically.
 */
export const STATES_NOT_RUN: readonly { readonly state: string; readonly status: "NOT_RUN"; readonly reason: string }[] = [
  ["zoom:200%-text", "200% browser text zoom is not run in this slice"],
  ["reflow:400%@1280", "400% reflow equivalent is not run in this slice"],
  ["interaction:keyboard", "keyboard operation of navigation and controls is not exercised"],
  ["interaction:touch", "touch operation and control sizing are not exercised"],
  ["javascript-enabled:interactive-pages", "pages with scripts are audited only in their no-script state"],
  ["media:print", "print rendering is not run in this slice"],
  ["media:forced-colors", "high-contrast / forced-colors rendering is not run in this slice"],
].map(([state, reason]) => ({ state: state as string, status: "NOT_RUN" as const, reason: reason as string }));

/** Resource limits.  Every audit is bounded so a pathological page cannot hang or flood CI. */
export interface Bounds {
  readonly maxRoutes: number;
  readonly maxTotalMs: number;
  readonly concurrency: number;
  readonly navigationTimeoutMs: number;
  readonly maxDetailsPerKindPerRoute: number;
  readonly maxRequestsPerRoute: number;
  readonly maxHtmlBytes: number;
  readonly maxReportBytes: number;
}

export const DEFAULT_BOUNDS: Bounds = {
  maxRoutes: 5_000,
  maxTotalMs: 30 * 60 * 1_000,
  concurrency: 4,
  navigationTimeoutMs: 30_000,
  maxDetailsPerKindPerRoute: 10,
  maxRequestsPerRoute: 300,
  maxHtmlBytes: 16 * 1024 * 1024,
  maxReportBytes: 16 * 1024 * 1024,
};

// ---------------------------------------------------------------------------
// Finding kinds and the blocking policy
// ---------------------------------------------------------------------------

export const FINDING_KINDS = [
  "page-overflow",
  "uncontained",
  "clipped",
  "scroll-region-inaccessible",
  "small-text",
  "no-viewport-meta",
  "zoom-disabled",
  "stylesheet-missing",
  "image-distorted",
  "load-error",
  "unexpected-request",
] as const;
export type FindingKind = (typeof FINDING_KINDS)[number];

/** Kinds that describe the whole document, not one viewport; recorded once, at the first width. */
export const DOCUMENT_LEVEL_KINDS: readonly FindingKind[] = ["no-viewport-meta", "zoom-disabled", "stylesheet-missing"];

export interface PolicyEntry {
  /** A blocking finding turns the verdict into FAIL. */
  readonly blocking: boolean;
  /** Required whenever `blocking` is false: why the kind is only reported, ideally with an issue link. */
  readonly reason?: string;
}

/**
 * THE policy table: the single place that decides what blocks a release.
 *
 * Today every kind blocks.  A rollout that must land before every defect is
 * fixed may flip one kind to `{ blocking: false, reason: "..." }`; the reason is
 * mandatory (checked by `policyProblems`) and the whole table is echoed in each
 * report so the relaxation is visible to reviewers.
 */
export const FINDING_POLICY: Readonly<Record<FindingKind, PolicyEntry>> = {
  "page-overflow": { blocking: true },
  uncontained: { blocking: true },
  clipped: { blocking: true },
  "scroll-region-inaccessible": { blocking: true },
  "small-text": { blocking: true },
  "no-viewport-meta": { blocking: true },
  "zoom-disabled": { blocking: true },
  "stylesheet-missing": { blocking: true },
  "image-distorted": { blocking: true },
  "load-error": { blocking: true },
  "unexpected-request": { blocking: true },
};

/** Problems with a policy table (a relaxed kind without a written reason, or a missing kind). */
export function policyProblems(policy: Readonly<Record<string, PolicyEntry>>): string[] {
  const problems: string[] = [];
  for (const kind of FINDING_KINDS) {
    const entry = policy[kind];
    if (entry === undefined) {
      problems.push(`policy has no entry for ${kind}`);
    } else if (!entry.blocking && (entry.reason === undefined || entry.reason.trim() === "")) {
      problems.push(`${kind} is reported-only without a written reason`);
    }
  }
  return problems;
}

// ---------------------------------------------------------------------------
// Mounts, inventory and URL mapping
// ---------------------------------------------------------------------------

/** A directory published at `prefix` (always `/coding-adventures/…/`). */
export interface Mount {
  readonly id: string;
  readonly prefix: string;
}

export interface HtmlFile {
  /** Path relative to the mount directory, `/`-separated. */
  readonly relativePath: string;
  readonly bytes: Uint8Array;
}

/** Turn a mount destination (`""`, `products`, `a/b/`) into its URL prefix, rejecting unsafe segments. */
export function mountPrefix(dest: string): string {
  const segments = dest.split("/").filter((segment) => segment !== "");
  for (const segment of segments) {
    if (segment === "." || segment === ".." || /[\\\0?#%]/.test(segment)) {
      throw new Error(`unsafe mount destination segment ${JSON.stringify(segment)}`);
    }
  }
  return SITE_BASE + (segments.length === 0 ? "" : `${segments.join("/")}/`);
}

/** True for a relative path that cannot escape its mount: no absolute form, no `..`, no backslash/NUL. */
export function isSafeRelativePath(relativePath: string): boolean {
  if (relativePath === "" || relativePath.startsWith("/") || /[\\\0]/.test(relativePath)) return false;
  return relativePath.split("/").every((segment) => segment !== "" && segment !== "." && segment !== "..");
}

/** The URL path a file is published at; `index.html` is published at its directory. */
export function routeUrlPath(prefix: string, relativePath: string): string {
  if (relativePath === "index.html") return prefix;
  if (relativePath.endsWith("/index.html")) return prefix + relativePath.slice(0, -"index.html".length);
  return prefix + relativePath;
}

export function sha256Hex(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

export function sha256Base64(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("base64");
}

export interface RouteIdentity {
  readonly mount: string;
  readonly relativePath: string;
  /** URL path the page is audited at. */
  readonly url: string;
  readonly sha256: string;
  /** Same digest, base64, the encoding the Forme deploy manifest uses. */
  readonly sha256Base64: string;
  readonly sizeBytes: number;
}

export interface InventoryResult {
  readonly routes: RouteIdentity[];
  /** Files that could not become routes (unsafe path, over the size bound). */
  readonly rejected: { readonly relativePath: string; readonly reason: string }[];
}

/** Inventory of one mount: every `*.html` becomes a route, sorted by URL for a stable report. */
export function buildInventory(mount: Mount, files: readonly HtmlFile[], maxHtmlBytes: number): InventoryResult {
  const routes: RouteIdentity[] = [];
  const rejected: { relativePath: string; reason: string }[] = [];
  for (const file of files) {
    if (!/\.html$/i.test(file.relativePath)) continue;
    if (!isSafeRelativePath(file.relativePath)) {
      rejected.push({ relativePath: file.relativePath, reason: "unsafe relative path" });
      continue;
    }
    if (file.bytes.byteLength > maxHtmlBytes) {
      rejected.push({ relativePath: file.relativePath, reason: `larger than ${maxHtmlBytes} bytes` });
      continue;
    }
    routes.push({
      mount: mount.id,
      relativePath: file.relativePath,
      url: routeUrlPath(mount.prefix, file.relativePath),
      sha256: sha256Hex(file.bytes),
      sha256Base64: sha256Base64(file.bytes),
      sizeBytes: file.bytes.byteLength,
    });
  }
  routes.sort((a, b) => (a.url < b.url ? -1 : a.url > b.url ? 1 : 0));
  return { routes, rejected };
}

/** Where a request is served from. */
export interface ServeTarget {
  readonly mount: string;
  readonly relativePath: string;
}

export type ServeIndex = ReadonlyMap<string, ServeTarget>;

/**
 * Index every file (not only HTML) of every mount by URL path, so the boundary
 * can answer a request only if it maps to a listed file.  Two mounts claiming one
 * URL is a configuration error.
 */
export function buildServeIndex(listings: readonly { readonly mount: Mount; readonly relativePaths: readonly string[] }[]): ServeIndex {
  const index = new Map<string, ServeTarget>();
  const claim = (url: string, target: ServeTarget): void => {
    const existing = index.get(url);
    if (existing !== undefined && (existing.mount !== target.mount || existing.relativePath !== target.relativePath)) {
      throw new Error(`URL ${url} is claimed by both ${existing.mount}:${existing.relativePath} and ${target.mount}:${target.relativePath}`);
    }
    index.set(url, target);
  };
  for (const { mount, relativePaths } of listings) {
    for (const relativePath of relativePaths) {
      if (!isSafeRelativePath(relativePath)) continue;
      const target = { mount: mount.id, relativePath };
      claim(mount.prefix + relativePath, target);
      if (relativePath === "index.html" || relativePath.endsWith("/index.html")) {
        claim(routeUrlPath(mount.prefix, relativePath), target);
      }
    }
  }
  return index;
}

/** Resolve a request's URL pathname (percent-encoded) to a listed file, or `null`. */
export function lookupRequest(index: ServeIndex, pathname: string): ServeTarget | null {
  let decoded: string;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    return null;
  }
  return index.get(decoded) ?? null;
}

// ---------------------------------------------------------------------------
// Deploy-manifest reconciliation
// ---------------------------------------------------------------------------

export interface ManifestHtmlEntry {
  readonly path: string;
  /** Base64 sha256 as written by Forme, when present. */
  readonly sha256?: string;
}

/**
 * Extract the `*.html` entries of a Forme `deploy-manifest.json` (`{ files: { path: { sha256, … } } }`).
 * Throws on a document that is not that shape: a manifest we cannot read must
 * not silently reconcile to "nothing missing".
 */
export function parseManifestHtmlEntries(jsonText: string): ManifestHtmlEntry[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch (error) {
    throw new Error(`deploy manifest is not valid JSON: ${(error as Error).message}`);
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) throw new Error("deploy manifest is not an object");
  const files = (parsed as { files?: unknown }).files;
  if (typeof files !== "object" || files === null || Array.isArray(files)) throw new Error("deploy manifest has no `files` object");
  const entries: ManifestHtmlEntry[] = [];
  for (const [path, value] of Object.entries(files as Record<string, unknown>)) {
    if (!/\.html$/i.test(path)) continue;
    const sha = typeof value === "object" && value !== null ? (value as { sha256?: unknown }).sha256 : undefined;
    entries.push(typeof sha === "string" ? { path, sha256: sha } : { path });
  }
  return entries.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

export interface Reconciliation {
  /** In the manifest, not audited: the omitted route. */
  readonly missingFromAudit: string[];
  /** Audited, not in the manifest. */
  readonly notInManifest: string[];
  /** In both, with different bytes. */
  readonly hashMismatch: string[];
  readonly ok: boolean;
}

/** Compare one mount's audited routes with its manifest's HTML entries. */
export function reconcile(routes: readonly RouteIdentity[], entries: readonly ManifestHtmlEntry[]): Reconciliation {
  const audited = new Map(routes.map((route) => [route.relativePath, route]));
  const listed = new Map(entries.map((entry) => [entry.path, entry]));
  const missingFromAudit = [...listed.keys()].filter((path) => !audited.has(path)).sort();
  const notInManifest = [...audited.keys()].filter((path) => !listed.has(path)).sort();
  const hashMismatch: string[] = [];
  for (const [path, entry] of listed) {
    const route = audited.get(path);
    if (route !== undefined && entry.sha256 !== undefined && entry.sha256 !== route.sha256Base64) hashMismatch.push(path);
  }
  hashMismatch.sort();
  return { missingFromAudit, notInManifest, hashMismatch, ok: missingFromAudit.length + notInManifest.length + hashMismatch.length === 0 };
}

export type ManifestStatus = "reconciled" | "mismatch" | "absent" | "absent-allowed";

export interface MountReconciliation extends Reconciliation {
  readonly mount: string;
  readonly manifest: ManifestStatus;
  readonly manifestPath?: string;
  readonly manifestHtmlCount?: number;
}

// ---------------------------------------------------------------------------
// Findings
// ---------------------------------------------------------------------------

/** What the in-page probe returns (untrusted: sanitised before use). */
export interface ProbeResult {
  readonly findings: readonly Record<string, unknown>[];
  readonly counts: Readonly<Record<string, number>>;
}

export interface Finding {
  readonly kind: FindingKind;
  readonly context: string;
  readonly width: number;
  readonly height: number;
  readonly detail: Readonly<Record<string, string | number | boolean>>;
}

const MAX_DETAIL_STRING = 240;
function defaultEvidenceHeight(width: number): number {
  return AUDIT_CONTEXTS[0]!.viewports.find((viewport) => viewport.width === width)?.height ?? 800;
}

/** Keep only scalar, bounded detail values from probe/boundary output. */
export function sanitizeDetail(raw: Readonly<Record<string, unknown>>): Record<string, string | number | boolean> {
  const out: Record<string, string | number | boolean> = {};
  for (const [key, value] of Object.entries(raw)) {
    if (key === "kind" || out[key] !== undefined) continue;
    if (typeof value === "string") out[key] = value.length > MAX_DETAIL_STRING ? `${value.slice(0, MAX_DETAIL_STRING)}…` : value;
    else if (typeof value === "number" && Number.isFinite(value)) out[key] = value;
    else if (typeof value === "boolean") out[key] = value;
  }
  return out;
}

export function isFindingKind(value: unknown): value is FindingKind {
  return typeof value === "string" && (FINDING_KINDS as readonly string[]).includes(value);
}

export type RouteStatus = "audited" | "load-error" | "not-audited";

export interface RouteResult extends RouteIdentity {
  status: RouteStatus;
  widthsAudited: number[];
  /** Exact context/viewport pairs completed, keyed by context id. */
  coverage: Record<string, string[]>;
  /** Duplicate or unexpected probe evidence makes the route incomplete. */
  coverageIssues: string[];
  /** kind -> width -> exact count (never capped). */
  counts: Partial<Record<FindingKind, Record<string, number>>>;
  /** kind -> context/viewport -> exact count; never collapsed across states. */
  evidenceCounts: Partial<Record<FindingKind, Record<string, number>>>;
  /** Capped details. */
  findings: Finding[];
  /** Details dropped by the per-kind cap or the report-size budget. */
  droppedDetails: number;
  /** Why the route is `not-audited` or `load-error`. */
  note?: string;
}

export function newRouteResult(identity: RouteIdentity): RouteResult {
  return { ...identity, status: "not-audited", widthsAudited: [], coverage: {}, coverageIssues: [], counts: {}, evidenceCounts: {}, findings: [], droppedDetails: 0 };
}

function bump(result: RouteResult, kind: FindingKind, width: number, by: number): void {
  const perWidth = (result.counts[kind] ??= {});
  perWidth[String(width)] = (perWidth[String(width)] ?? 0) + by;
}

function recordedOfKind(result: RouteResult, kind: FindingKind): number {
  let n = 0;
  for (const finding of result.findings) if (finding.kind === kind) n += 1;
  return n;
}

/** Record one finding: exact count always, detail only while under the per-kind cap. */
export function recordFinding(result: RouteResult, kind: FindingKind, width: number, detail: Readonly<Record<string, unknown>>, bounds: Bounds, countOnly = false): void {
  bump(result, kind, width, 1);
  const context = typeof detail.context === "string" ? detail.context : "light-portrait";
  const height = typeof detail.height === "number" ? detail.height : defaultEvidenceHeight(width);
  const key = `${context}@${width}x${height}`;
  const perEvidence = (result.evidenceCounts[kind] ??= {});
  perEvidence[key] = (perEvidence[key] ?? 0) + 1;
  if (countOnly || recordedOfKind(result, kind) >= bounds.maxDetailsPerKindPerRoute) {
    result.droppedDetails += 1;
    return;
  }
  result.findings.push({ kind, context, width, height, detail: sanitizeDetail(detail) });
}

/**
 * Fold one width's probe output into the route.  `probe.counts` carries the
 * exact per-kind totals (the probe itself caps the details it sends), so the
 * count stays exact even when details were dropped at either layer.
 */
export function recordProbe(result: RouteResult, width: number, probe: ProbeResult, bounds: Bounds, context = "light-portrait", height = defaultEvidenceHeight(width)): void {
  const evidenceKey = `${width}x${height}`;
  const completed = (result.coverage[context] ??= []);
  if (completed.includes(evidenceKey)) result.coverageIssues.push(`duplicate evidence ${context}@${evidenceKey}`);
  else completed.push(evidenceKey);
  const detailsByKind = new Map<FindingKind, number>();
  for (const raw of probe.findings) {
    const kind = raw.kind;
    if (!isFindingKind(kind)) continue;
    detailsByKind.set(kind, (detailsByKind.get(kind) ?? 0) + 1);
    if (recordedOfKind(result, kind) >= bounds.maxDetailsPerKindPerRoute) {
      result.droppedDetails += 1;
    } else {
      const perEvidence = (result.evidenceCounts[kind] ??= {});
      const key = `${context}@${width}x${height}`;
      perEvidence[key] = (perEvidence[key] ?? 0) + 1;
      result.findings.push({ kind, context, width, height, detail: sanitizeDetail(raw) });
    }
  }
  for (const kind of FINDING_KINDS) {
    const reported = probe.counts[kind];
    const total = typeof reported === "number" && Number.isFinite(reported) ? Math.max(0, Math.floor(reported)) : 0;
    // A probe that lists details but forgot the count must not under-report.
    const exact = Math.max(total, detailsByKind.get(kind) ?? 0);
    if (exact > 0) {
      bump(result, kind, width, exact);
      const perEvidence = (result.evidenceCounts[kind] ??= {});
      perEvidence[`${context}@${width}x${height}`] = Math.max(perEvidence[`${context}@${width}x${height}`] ?? 0, exact);
    }
  }
  if (context === "light-portrait" && !result.widthsAudited.includes(width)) result.widthsAudited.push(width);
}

/** Mark a route as failed to audit (navigation, timeout, probe error) with a blocking `load-error`. */
export function recordLoadError(result: RouteResult, width: number, message: string, bounds: Bounds): void {
  recordFinding(result, "load-error", width, { message }, bounds);
  result.status = "load-error";
  result.note = message.slice(0, MAX_DETAIL_STRING);
}

/** Validate that context labels describe unique, real viewport/media-query states. */
export function contextMatrixProblems(contexts: readonly AuditContext[]): string[] {
  const problems: string[] = [];
  const ids = new Set<string>();
  if (!Array.isArray(contexts) || contexts.length === 0) return ["no responsive contexts were declared"];
  for (const context of contexts) {
    if (context === null || typeof context !== "object") {
      problems.push("context entry is not an object");
      continue;
    }
    if (typeof context.id !== "string" || context.id.trim() === "") problems.push("context id is empty");
    else if (ids.has(context.id)) problems.push(`duplicate context id ${context.id}`);
    else ids.add(context.id);
    if (context.theme !== "light" && context.theme !== "dark") problems.push(`invalid theme for context ${context.id}`);
    if (context.orientation !== "portrait" && context.orientation !== "landscape") problems.push(`invalid orientation for context ${context.id}`);
    if (!Array.isArray(context.viewports) || context.viewports.length === 0) {
      problems.push(`context ${context.id} has no viewports`);
      continue;
    }
    const cells = new Set<string>();
    for (const viewport of context.viewports) {
      if (viewport === null || typeof viewport !== "object" || !Number.isSafeInteger(viewport.width) || !Number.isSafeInteger(viewport.height) || viewport.width <= 0 || viewport.height <= 0) {
        problems.push(`context ${context.id} has an invalid viewport`);
        continue;
      }
      const cell = `${viewport.width}x${viewport.height}`;
      if (cells.has(cell)) problems.push(`context ${context.id} repeats viewport ${cell}`);
      cells.add(cell);
      const matches = context.orientation === "portrait" ? viewport.height > viewport.width : viewport.width > viewport.height;
      if (!matches) problems.push(`context ${context.id} labels ${cell} with the wrong orientation`);
    }
  }
  return problems;
}

/** Close a route: `audited` only if every declared context/viewport cell ran. */
export function finalizeRoute(result: RouteResult, widths: readonly number[], contexts: readonly AuditContext[] = AUDIT_CONTEXTS): RouteResult {
  if (result.status === "load-error") return result;
  const contextErrors = contextMatrixProblems(contexts);
  if (contextErrors.length > 0) {
    result.status = "not-audited";
    result.note = `invalid responsive evidence matrix: ${contextErrors[0]}`;
    return result;
  }
  const expected = new Map(contexts.map((context) => [context.id, new Set(context.viewports.map(({ width, height }) => `${width}x${height}`))]));
  for (const [contextId, cells] of Object.entries(result.coverage)) {
    const allowed = expected.get(contextId);
    if (allowed === undefined) result.coverageIssues.push(`unexpected context ${contextId}`);
    const seen = new Set<string>();
    for (const cell of cells) {
      if (seen.has(cell)) result.coverageIssues.push(`duplicate evidence ${contextId}@${cell}`);
      if (allowed === undefined || !allowed.has(cell)) result.coverageIssues.push(`unexpected evidence ${contextId}@${cell}`);
      seen.add(cell);
    }
  }
  const complete = widths.every((width) => result.widthsAudited.includes(width)) &&
    contexts.every((context) => context.viewports.every(({ width, height }) => result.coverage[context.id]?.filter((item) => item === `${width}x${height}`).length === 1)) &&
    result.coverageIssues.length === 0;
  result.status = complete ? "audited" : "not-audited";
  if (!complete && result.note === undefined) result.note = "not audited at every required context/viewport";
  return result;
}

// ---------------------------------------------------------------------------
// Verdict
// ---------------------------------------------------------------------------

export type Verdict = "PASS" | "FAIL" | "INCOMPLETE";

export interface VerdictInput {
  readonly routes: readonly RouteResult[];
  readonly reconciliations: readonly MountReconciliation[];
  readonly policy: Readonly<Record<FindingKind, PolicyEntry>>;
  readonly widths: readonly number[];
  readonly browserVersion: string | undefined;
  /** Routes the bounds prevented from being audited are already `not-audited` in `routes`. */
  readonly rejected: readonly { readonly relativePath: string; readonly reason: string }[];
  readonly coverageProblems?: readonly string[];
}

export interface VerdictResult {
  readonly verdict: Verdict;
  readonly reasons: string[];
  readonly blockingFindings: number;
  readonly reportedOnlyFindings: number;
}

/**
 * FAIL beats INCOMPLETE beats PASS: a known defect is never hidden behind
 * "also, some evidence is missing", and PASS requires that nothing is missing.
 */
export function decideVerdict(input: VerdictInput): VerdictResult {
  const reasons: string[] = [];
  let blockingFindings = 0;
  let reportedOnlyFindings = 0;
  const blockingKinds = new Map<FindingKind, number>();
  for (const route of input.routes) {
    for (const kind of FINDING_KINDS) {
      const perWidth = route.counts[kind];
      if (perWidth === undefined) continue;
      const total = Object.values(perWidth).reduce((sum, n) => sum + n, 0);
      if (input.policy[kind].blocking) {
        blockingFindings += total;
        blockingKinds.set(kind, (blockingKinds.get(kind) ?? 0) + total);
      } else {
        reportedOnlyFindings += total;
      }
    }
  }
  for (const [kind, total] of blockingKinds) reasons.push(`${total} blocking ${kind} finding(s)`);

  const gaps: string[] = [];
  const policyIssues = policyProblems(input.policy);
  for (const issue of policyIssues) gaps.push(`invalid policy: ${issue}`);
  if (input.routes.length === 0) gaps.push("no routes were inventoried");
  if (input.browserVersion === undefined || input.browserVersion === "") gaps.push("browser version unknown");
  const notAudited = input.routes.filter((route) => route.status !== "audited");
  if (notAudited.length > 0) gaps.push(`${notAudited.length} route(s) missing required responsive evidence`);
  for (const reconciliation of input.reconciliations) {
    if (reconciliation.manifest === "absent") gaps.push(`mount ${reconciliation.mount}: no deploy manifest to reconcile against`);
    if (reconciliation.missingFromAudit.length > 0) gaps.push(`mount ${reconciliation.mount}: ${reconciliation.missingFromAudit.length} route(s) in the manifest but not audited`);
    if (reconciliation.notInManifest.length > 0) gaps.push(`mount ${reconciliation.mount}: ${reconciliation.notInManifest.length} audited route(s) not in the manifest`);
    if (reconciliation.hashMismatch.length > 0) gaps.push(`mount ${reconciliation.mount}: ${reconciliation.hashMismatch.length} route(s) differ from the manifest's bytes`);
    if (reconciliation.manifest === "absent-allowed") reasons.push(`mount ${reconciliation.mount}: manifest absent (explicitly allowed); inventory not reconciled`);
  }
  if (input.rejected.length > 0) gaps.push(`${input.rejected.length} HTML file(s) could not be inventoried`);
  for (const problem of input.coverageProblems ?? []) gaps.push(`invalid responsive evidence matrix: ${problem}`);

  if (blockingFindings > 0) {
    reasons.push(...gaps);
    return { verdict: "FAIL", reasons, blockingFindings, reportedOnlyFindings };
  }
  if (gaps.length > 0) {
    reasons.push(...gaps);
    return { verdict: "INCOMPLETE", reasons, blockingFindings, reportedOnlyFindings };
  }
  if (reportedOnlyFindings > 0) reasons.push(`${reportedOnlyFindings} reported-only finding(s) (see policy)`);
  return { verdict: "PASS", reasons, blockingFindings, reportedOnlyFindings };
}

// ---------------------------------------------------------------------------
// Summary and report
// ---------------------------------------------------------------------------

export interface KindSummary {
  /** Findings over all routes and widths. */
  total: number;
  /** Findings per width. */
  byWidth: Record<string, number>;
  /** Findings keyed by context and complete viewport pair. */
  byEvidence: Record<string, number>;
  /** Distinct routes with at least one. */
  routes: number;
  blocking: boolean;
}

export function summarize(routes: readonly RouteResult[], policy: Readonly<Record<FindingKind, PolicyEntry>>): Partial<Record<FindingKind, KindSummary>> {
  const out: Partial<Record<FindingKind, KindSummary>> = {};
  for (const route of routes) {
    for (const kind of FINDING_KINDS) {
      const perWidth = route.counts[kind];
      if (perWidth === undefined) continue;
      const entry = (out[kind] ??= { total: 0, byWidth: {}, byEvidence: {}, routes: 0, blocking: policy[kind].blocking });
      entry.routes += 1;
      for (const [width, n] of Object.entries(perWidth)) {
        entry.total += n;
        entry.byWidth[width] = (entry.byWidth[width] ?? 0) + n;
      }
      for (const [evidence, n] of Object.entries(route.evidenceCounts[kind] ?? {})) {
        entry.byEvidence[evidence] = (entry.byEvidence[evidence] ?? 0) + n;
      }
    }
  }
  return out;
}

export interface ReportInput {
  readonly browser: { readonly product: string; readonly version: string } | undefined;
  readonly widths: readonly number[];
  readonly bounds: Bounds;
  readonly policy: Readonly<Record<FindingKind, PolicyEntry>>;
  readonly mounts: readonly (Mount & { readonly dir?: string })[];
  readonly routes: readonly RouteResult[];
  readonly reconciliations: readonly MountReconciliation[];
  readonly rejected: readonly { readonly relativePath: string; readonly reason: string }[];
  readonly unexpectedRequests: readonly string[];
  readonly elapsedMs: number;
}

export interface Report {
  readonly schema: typeof REPORT_SCHEMA;
  readonly verdict: Verdict;
  readonly verdictReasons: string[];
  readonly browser: { product: string; version: string } | null;
  readonly widths: readonly number[];
  readonly contexts: readonly AuditContext[];
  readonly theme: ThemeName | "mixed";
  readonly statesRun: readonly string[];
  readonly statesNotRun: readonly { readonly state: string; readonly status: "NOT_RUN"; readonly reason: string }[];
  readonly coverageProblems: readonly string[];
  readonly policy: Readonly<Record<FindingKind, PolicyEntry>>;
  readonly bounds: Bounds;
  readonly mounts: readonly (Mount & { readonly dir?: string })[];
  readonly reconciliation: readonly MountReconciliation[];
  readonly rejected: readonly { readonly relativePath: string; readonly reason: string }[];
  readonly elapsedMs: number;
  readonly summary: {
    readonly routes: number;
    readonly routesByStatus: Record<RouteStatus, number>;
    readonly blockingFindings: number;
    readonly reportedOnlyFindings: number;
    readonly byKind: Partial<Record<FindingKind, KindSummary>>;
  };
  readonly unexpectedRequests: readonly string[];
  routes: RouteResult[];
  truncated: boolean;
}

/** Assemble the report (before the size budget is applied). */
export function buildReport(input: ReportInput): Report {
  const contexts = AUDIT_CONTEXTS;
  const coverageProblems = contextMatrixProblems(contexts);
  const routes = input.routes.map((route) => {
    const copy: RouteResult = {
      ...route,
      widthsAudited: [...route.widthsAudited],
      coverage: Object.fromEntries(Object.entries(route.coverage).map(([id, cells]) => [id, [...cells]])),
      coverageIssues: [...route.coverageIssues],
      counts: Object.fromEntries(Object.entries(route.counts).map(([kind, counts]) => [kind, { ...counts }])),
      evidenceCounts: Object.fromEntries(Object.entries(route.evidenceCounts).map(([kind, counts]) => [kind, { ...counts }])),
      findings: [...route.findings],
    };
    return finalizeRoute(copy, input.widths, contexts);
  }).sort((a, b) => (a.url < b.url ? -1 : a.url > b.url ? 1 : 0));
  const browserIdentified = input.browser?.product !== undefined && input.browser.product !== "" && input.browser.version !== undefined && input.browser.version !== "";
  const browser = browserIdentified ? input.browser : undefined;
  const completedContexts = new Set(browserIdentified ? routes.flatMap((route) => Object.entries(route.coverage).filter(([, cells]) => cells.length > 0).map(([id]) => id)) : []);
  const statesRun = browserIdentified && completedContexts.size > 0
    ? ["javascript-disabled", ...contexts.filter((context) => completedContexts.has(context.id)).map((context) => `context:${context.id}`)]
    : [];
  const statesNotRun = [
    ...STATES_NOT_RUN,
    ...contexts.filter((context) => !completedContexts.has(context.id)).map((context) => ({
      state: `context:${context.id}`,
      status: "NOT_RUN" as const,
      reason: browserIdentified ? "no probe completed in this context" : "browser was not identified, so no context is claimed as run",
    })),
  ];
  const decision = decideVerdict({
    routes,
    reconciliations: input.reconciliations,
    policy: input.policy,
    widths: input.widths,
    browserVersion: browser?.version,
    rejected: input.rejected,
    coverageProblems,
  });
  const routesByStatus: Record<RouteStatus, number> = { audited: 0, "load-error": 0, "not-audited": 0 };
  for (const route of routes) routesByStatus[route.status] += 1;
  return {
    schema: REPORT_SCHEMA,
    verdict: decision.verdict,
    verdictReasons: decision.reasons,
    browser: browser ?? null,
    widths: [...new Set(contexts.flatMap((context) => context.viewports.map((viewport) => viewport.width)))].sort((a, b) => a - b),
    contexts,
    theme: AUDIT_THEME,
    statesRun,
    statesNotRun,
    coverageProblems,
    policy: input.policy,
    bounds: input.bounds,
    mounts: input.mounts,
    reconciliation: input.reconciliations,
    rejected: input.rejected,
    elapsedMs: input.elapsedMs,
    summary: {
      routes: routes.length,
      routesByStatus,
      blockingFindings: decision.blockingFindings,
      reportedOnlyFindings: decision.reportedOnlyFindings,
      byKind: summarize(routes, input.policy),
    },
    unexpectedRequests: input.unexpectedRequests,
    routes,
    truncated: false,
  };
}

/** Serialised size in bytes. */
export function reportBytes(report: Report): number {
  return Buffer.byteLength(JSON.stringify(report, null, 1), "utf8");
}

/**
 * Enforce the report-size bound.  Counts, hashes and the verdict are never
 * dropped; per-route finding details are removed (last routes first) until the
 * document fits, and the report says it was truncated.  If it still does not fit
 * with no details at all, route entries without findings are the only thing
 * left to shrink, so the function throws rather than emit an oversized file.
 */
export function enforceReportBudget(report: Report, maxBytes: number): Report {
  if (reportBytes(report) <= maxBytes) return report;
  report.truncated = true;
  for (let i = report.routes.length - 1; i >= 0 && reportBytes(report) > maxBytes; i -= 1) {
    const route = report.routes[i]!;
    route.droppedDetails += route.findings.length;
    route.findings = [];
  }
  if (reportBytes(report) > maxBytes) {
    throw new Error(`report exceeds ${maxBytes} bytes even without finding details`);
  }
  return report;
}

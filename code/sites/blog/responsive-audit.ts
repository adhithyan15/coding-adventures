/**
 * Effectful boundary of the PF02a responsive geometry gate.
 *
 * The decisions live in `responsive-audit-core.ts` (pure) and the measurements
 * in `responsive-probe.ts` (in-page).  This file wires them to the host:
 *
 *   - reads the named dist directories and manifests          (AuditHost)
 *   - drives Chrome through Playwright (`chromium`) at `CHROME_PATH`   (BrowserDriver)
 *   - writes one JSON report                                   (AuditHost)
 *
 * Capabilities are explicit (CLAUDE.md rules 16-19):
 *
 *   read    the dist directories named on the command line, plus the one
 *           manifest next to each (or named with --manifest)
 *   write   the single --out path
 *   process the single Chrome executable named by CHROME_PATH
 *   network none.  The page is navigated to a reserved `.invalid` origin and
 *           EVERY request is intercepted: those that map to a listed file are
 *           answered from memory/disk, all others are aborted and recorded as
 *           `unexpected-request`.  Chrome is also started with a resolver rule
 *           that fails every hostname, so a bypassed interception still cannot
 *           reach a real server.
 *
 * `runAudit` takes the host and the driver as arguments, so the whole run loop
 * (bounds, concurrency, reconciliation, report) is unit-tested with fakes and
 * only `createPlaywrightDriver` needs a real browser.
 *
 * Exit codes: 0 PASS, 1 FAIL, 2 INCOMPLETE, 3 usage or environment error.
 */
import { lstat, mkdir, readdir, readFile, realpath, writeFile } from "node:fs/promises";
import { dirname, extname, isAbsolute, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { chromium, type Browser, type BrowserContext, type Page, type Route } from "@playwright/test";
import {
  AUDIT_WIDTHS,
  AUDIT_CONTEXTS,
  DEFAULT_BOUNDS,
  FINDING_POLICY,
  MIN_RENDERED_FONT_PX,
  buildInventory,
  buildReport,
  buildServeIndex,
  enforceReportBudget,
  finalizeRoute,
  lookupRequest,
  mountPrefix,
  newRouteResult,
  parseManifestHtmlEntries,
  reconcile,
  recordFinding,
  recordLoadError,
  recordProbe,
  type Bounds,
  type AuditContext,
  type HtmlFile,
  type Mount,
  type MountReconciliation,
  type ProbeResult,
  type Report,
  type RouteIdentity,
  type RouteResult,
  type ServeIndex,
} from "./responsive-audit-core.js";
import { probe, type ProbeOptions } from "./responsive-probe.js";

/** Reserved TLD (RFC 6761): can never resolve, so nothing real is ever contacted. */
export const AUDIT_ORIGIN = "https://pages.invalid";
const MAX_ASSET_BYTES = 32 * 1024 * 1024;
const MAX_LISTED_FILES = 200_000;
const MAX_UNEXPECTED_LISTED = 100;

const CONTENT_TYPES: Readonly<Record<string, string>> = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".gif": "image/gif",
  ".webp": "image/webp",
  ".avif": "image/avif",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
  ".otf": "font/otf",
  ".ico": "image/x-icon",
  ".xml": "application/xml",
  ".txt": "text/plain; charset=utf-8",
};

// ---------------------------------------------------------------------------
// Narrow adapters
// ---------------------------------------------------------------------------

/** The only host file access the audit needs. */
export interface AuditHost {
  /** All regular files under `dir` as `/`-separated relative paths (symlinks are not followed). */
  listFiles(dir: string): Promise<string[]>;
  /** Bytes of `relativePath` under `dir`, or `null` if it is not a regular file inside `dir`. */
  readFile(dir: string, relativePath: string, maxBytes: number): Promise<Uint8Array | null>;
  /** UTF-8 text of a file, or `null` when it does not exist. */
  readOptionalText(path: string): Promise<string | null>;
  /**
   * Where Forme leaves the deploy manifest for a dist directory:
   * `<dir>/../.forme/deploy-input/deploy-manifest.json`, spelled in the host's
   * own path syntax.  The core never joins or resolves host paths itself --
   * it treats them as opaque strings -- so the same audit runs unchanged
   * against a POSIX disk, a Windows disk (`C:\\site\\dist`) or an in-memory
   * test host.  Only the host knows what ".." means for its paths.
   */
  defaultManifestPath(dir: string): string;
  writeReport(path: string, text: string): Promise<void>;
  now(): number;
}

/** What the page-facing resolver answers for one request. */
export type Resolution =
  | { readonly kind: "serve"; readonly status: 200; readonly contentType: string; readonly body: Uint8Array }
  | { readonly kind: "reject"; readonly reason: string };

export interface RouteProbeRequest {
  readonly url: string;
  readonly widths: readonly number[];
  readonly contexts: readonly AuditContext[];
  readonly probeOptionsFor: (width: number, first: boolean) => ProbeOptions;
  readonly resolve: (requestUrl: string) => Promise<Resolution>;
  readonly navigationTimeoutMs: number;
  readonly maxRequests: number;
}

export interface RouteProbeOutcome {
  readonly perViewport: { readonly context: string; readonly width: number; readonly height: number; readonly result: ProbeResult }[];
  /** Rejected request URLs (de-duplicated). */
  readonly rejectedRequests: string[];
  /** Set when navigation, evaluation or a timeout failed. */
  readonly error?: string;
}

export interface BrowserDriver {
  version(): Promise<{ product: string; version: string }>;
  /** Open one worker (a browser tab) that can audit routes one after another. */
  openWorker(): Promise<{ probeRoute(request: RouteProbeRequest): Promise<RouteProbeOutcome>; close(): Promise<void> }>;
  close(): Promise<void>;
}

// ---------------------------------------------------------------------------
// Audit run
// ---------------------------------------------------------------------------

export interface MountConfig {
  /** Directory published at `/coding-adventures/<dest>/`. */
  readonly dir: string;
  readonly dest: string;
  /** Explicit manifest path; otherwise `<dir>/../.forme/deploy-input/deploy-manifest.json` is tried. */
  readonly manifest?: string;
}

export interface AuditConfig {
  readonly mounts: readonly MountConfig[];
  readonly widths?: readonly number[];
  readonly bounds?: Partial<Bounds>;
  readonly allowMissingManifest?: boolean;
}

export function resolveMountId(dest: string, taken: ReadonlySet<string>): string {
  const base = dest === "" ? "root" : dest.replace(/\/+$/, "");
  let id = base;
  for (let n = 2; taken.has(id); n += 1) id = `${base}-${n}`;
  return id;
}

/** The expression evaluated in the page: the probe source plus a shim for tooling-injected helpers. */
export function buildProbeExpression(options: ProbeOptions): string {
  if (!Number.isFinite(options.minFont) || !Number.isFinite(options.maxDetailsPerKind)) {
    throw new TypeError("buildProbeExpression: numeric probe options must be finite");
  }
  const minFont = Number(options.minFont);
  const documentChecks = Boolean(options.documentChecks);
  const maxDetailsPerKind = Number(options.maxDetailsPerKind);
  const serializedOptions = `{"minFont":${minFont},"documentChecks":${documentChecks},"maxDetailsPerKind":${maxDetailsPerKind}}`;
  return `(() => { const __name = (f) => f; return (${probe.toString()})(${serializedOptions}); })()`;
}

export async function runAudit(config: AuditConfig, host: AuditHost, driver: BrowserDriver): Promise<Report> {
  const startedAt = host.now();
  const bounds: Bounds = { ...DEFAULT_BOUNDS, ...config.bounds };
  const widths = config.widths ?? AUDIT_WIDTHS;
  const browser = await driver.version();

  // 1. Inventory every mount: list, read HTML bytes once (hashed AND served from this copy).
  const mounts: (Mount & { dir: string })[] = [];
  const htmlBytes = new Map<string, Uint8Array>(); // `${mount}\0${relativePath}`
  const routes: RouteIdentity[] = [];
  const rejected: { relativePath: string; reason: string }[] = [];
  const listings: { mount: Mount; relativePaths: string[] }[] = [];
  const reconciliations: MountReconciliation[] = [];
  const taken = new Set<string>();
  for (const config1 of config.mounts) {
    const id = resolveMountId(config1.dest, taken);
    taken.add(id);
    // `dir` stays exactly as the caller spelled it: an opaque host path (the CLI
    // resolves it to an absolute native path at the boundary, before calling us).
    const mount = { id, prefix: mountPrefix(config1.dest), dir: config1.dir };
    mounts.push(mount);
    const relativePaths = await host.listFiles(mount.dir);
    listings.push({ mount, relativePaths });
    const files: HtmlFile[] = [];
    for (const relativePath of relativePaths) {
      if (!/\.html$/i.test(relativePath)) continue;
      const bytes = await host.readFile(mount.dir, relativePath, bounds.maxHtmlBytes);
      if (bytes === null) {
        rejected.push({ relativePath: `${id}:${relativePath}`, reason: "unreadable or larger than the HTML size bound" });
        continue;
      }
      files.push({ relativePath, bytes });
      htmlBytes.set(`${id}\0${relativePath}`, bytes);
    }
    const inventory = buildInventory(mount, files, bounds.maxHtmlBytes);
    for (const item of inventory.rejected) rejected.push({ relativePath: `${id}:${item.relativePath}`, reason: item.reason });
    routes.push(...inventory.routes);

    // 2. Reconcile against the deploy manifest (explicit, or next to the dist directory).
    const manifestPath = config1.manifest ?? host.defaultManifestPath(mount.dir);
    const manifestText = await host.readOptionalText(manifestPath);
    if (manifestText === null) {
      if (config1.manifest !== undefined) throw new Error(`manifest not found: ${config1.manifest}`);
      reconciliations.push({
        mount: id,
        manifest: config.allowMissingManifest === true ? "absent-allowed" : "absent",
        missingFromAudit: [],
        notInManifest: [],
        hashMismatch: [],
        ok: config.allowMissingManifest === true,
      });
    } else {
      const entries = parseManifestHtmlEntries(manifestText);
      const result = reconcile(inventory.routes, entries);
      reconciliations.push({ mount: id, manifest: result.ok ? "reconciled" : "mismatch", manifestPath, manifestHtmlCount: entries.length, ...result });
    }
  }
  const index: ServeIndex = buildServeIndex(listings);

  // 3. Resolver: the ONLY way the browser reads anything.
  const mountDirs = new Map(mounts.map((mount) => [mount.id, mount.dir]));
  const resolver = async (requestUrl: string): Promise<Resolution> => {
    let url: URL;
    try {
      url = new URL(requestUrl);
    } catch {
      return { kind: "reject", reason: "unparsable URL" };
    }
    if (url.origin !== AUDIT_ORIGIN) return { kind: "reject", reason: "foreign origin" };
    const target = lookupRequest(index, url.pathname);
    if (target === null) return { kind: "reject", reason: "no audited file at this path" };
    const key = `${target.mount}\0${target.relativePath}`;
    const dir = mountDirs.get(target.mount);
    const cached = htmlBytes.get(key);
    const body = cached ?? (dir === undefined ? null : await host.readFile(dir, target.relativePath, MAX_ASSET_BYTES));
    if (body === null) return { kind: "reject", reason: "file unreadable or over the size bound" };
    const contentType = CONTENT_TYPES[extname(target.relativePath).toLowerCase()] ?? "application/octet-stream";
    return { kind: "serve", status: 200, contentType, body };
  };

  // 4. Audit routes with bounded concurrency, route count and wall-clock time.
  const results: RouteResult[] = routes.map((route) => newRouteResult(route));
  const unexpected = new Set<string>();
  const deadline = startedAt + bounds.maxTotalMs;
  let next = 0;
  const worker = async (): Promise<void> => {
    let session = await driver.openWorker();
    try {
      for (;;) {
        const position = next;
        next += 1;
        const result = results[position];
        if (result === undefined) return;
        if (position >= bounds.maxRoutes) {
          result.note = `not audited: route cap of ${bounds.maxRoutes} reached`;
          continue;
        }
        if (host.now() > deadline) {
          result.note = `not audited: run-time bound of ${bounds.maxTotalMs} ms reached`;
          continue;
        }
        const outcome = await session.probeRoute({
          url: AUDIT_ORIGIN + result.url,
          widths,
          contexts: AUDIT_CONTEXTS,
          probeOptionsFor: (_width, first) => ({ minFont: MIN_RENDERED_FONT_PX, documentChecks: first, maxDetailsPerKind: bounds.maxDetailsPerKindPerRoute }),
          resolve: resolver,
          navigationTimeoutMs: bounds.navigationTimeoutMs,
          maxRequests: bounds.maxRequestsPerRoute,
        });
        const seen = new Set<string>();
        for (const entry of outcome.perViewport) {
          const context = AUDIT_CONTEXTS.find((candidate) => candidate.id === entry.context);
          const expected = context?.viewports.some((viewport) => viewport.width === entry.width && viewport.height === entry.height) === true;
          const key = `${entry.context}@${entry.width}x${entry.height}`;
          if (!expected) {
            result.coverageIssues.push(`unexpected evidence ${key}`);
            continue;
          }
          if (seen.has(key)) result.coverageIssues.push(`duplicate evidence ${key}`);
          seen.add(key);
          recordProbe(result, entry.width, entry.result, bounds, entry.context, entry.height);
        }
        for (const requestUrl of outcome.rejectedRequests) {
          recordFinding(result, "unexpected-request", widths[0] ?? 0, { url: requestUrl, context: "audit", height: 0 }, bounds);
          if (unexpected.size < MAX_UNEXPECTED_LISTED) unexpected.add(requestUrl.slice(0, 240));
        }
        if (outcome.error !== undefined) {
          recordFinding(result, "load-error", widths[0] ?? 0, { message: outcome.error, context: "unknown", height: 0 }, bounds);
          result.status = "load-error";
          result.note = outcome.error.slice(0, 240);
          // A failed page may be wedged; replace its tab before continuing.
          await session.close().catch(() => undefined);
          session = await driver.openWorker();
        }
        finalizeRoute(result, widths, AUDIT_CONTEXTS);
      }
    } finally {
      await session.close().catch(() => undefined);
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(bounds.concurrency, results.length || 1)) }, worker));

  // 5. Report.
  const report = buildReport({
    browser,
    widths,
    bounds,
    policy: FINDING_POLICY,
    mounts: mounts.map((mount) => ({ id: mount.id, prefix: mount.prefix, dir: mount.dir })),
    routes: results,
    reconciliations,
    rejected,
    unexpectedRequests: [...unexpected],
    elapsedMs: host.now() - startedAt,
  });
  return enforceReportBudget(report, bounds.maxReportBytes);
}

// ---------------------------------------------------------------------------
// Real host
// ---------------------------------------------------------------------------

export function createNodeHost(): AuditHost {
  return {
    async listFiles(dir) {
      const root = await realpath(dir);
      const out: string[] = [];
      const walk = async (current: string, prefix: string): Promise<void> => {
        for (const entry of await readdir(current, { withFileTypes: true })) {
          if (out.length >= MAX_LISTED_FILES) throw new Error(`more than ${MAX_LISTED_FILES} files under ${dir}`);
          const relative = prefix === "" ? entry.name : `${prefix}/${entry.name}`;
          if (entry.isDirectory()) await walk(resolve(current, entry.name), relative);
          else if (entry.isFile()) out.push(relative);
          // symlinks and special files are neither listed nor served
        }
      };
      await walk(root, "");
      return out.sort();
    },
    async readFile(dir, relativePath, maxBytes) {
      const root = await realpath(dir);
      const full = resolve(root, relativePath);
      if (!full.startsWith(root + sep)) return null;
      const info = await lstat(full).catch(() => null);
      if (info === null || !info.isFile() || info.size > maxBytes) return null;
      // lstat only vets the last path component.  Re-resolve the whole path so a
      // parent directory swapped for a symlink after listing cannot lead outside
      // the mount (time-of-check/time-of-use between listFiles and readFile).
      const real = await realpath(full).catch(() => null);
      if (real === null || !real.startsWith(root + sep)) return null;
      return new Uint8Array(await readFile(full));
    },
    async readOptionalText(path) {
      try {
        return await readFile(path, "utf8");
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;
        throw error;
      }
    },
    defaultManifestPath(dir) {
      return resolve(dir, "..", ".forme", "deploy-input", "deploy-manifest.json");
    },
    async writeReport(path, text) {
      await mkdir(dirname(path), { recursive: true });
      await writeFile(path, text, "utf8");
    },
    now: () => Date.now(),
  };
}

// ---------------------------------------------------------------------------
// Playwright driver (`chromium` from the approved @playwright/test package)
// ---------------------------------------------------------------------------

const CHROME_ARGS = [
  // Defense in depth: even if request interception were bypassed, no hostname resolves.
  "--host-resolver-rules=MAP * ~NOTFOUND",
  "--disable-dev-shm-usage",
  "--disable-extensions",
  "--disable-background-networking",
  "--no-first-run",
  "--no-default-browser-check",
];

export async function createPlaywrightDriver(chromePath: string): Promise<BrowserDriver> {
  // Playwright adds `--no-sandbox` unless `chromiumSandbox: true`.  Keep Chrome's
  // sandbox on everywhere except as root (typical in containers), where Chrome
  // refuses to start with it; CI runs unprivileged with CHROME_DEVEL_SANDBOX.
  const isRoot = typeof process.getuid === "function" && process.getuid() === 0;
  const browser: Browser = await chromium.launch({
    executablePath: chromePath,
    headless: true,
    args: CHROME_ARGS,
    chromiumSandbox: !isRoot,
    handleSIGINT: true,
  });
  return {
    async version() {
      // Playwright reports the bare version, e.g. "158.0.8127.88".
      return { product: "HeadlessChrome", version: browser.version() };
    },
    async openWorker() {
      const context: BrowserContext = await browser.newContext({
        javaScriptEnabled: false,
        colorScheme: "light",
        deviceScaleFactor: 1,
        serviceWorkers: "block",
        viewport: { width: 320, height: 800 },
      });
      const page: Page = await context.newPage();
      let active: RouteProbeRequest | undefined;
      let rejected = new Set<string>();
      let requests = 0;
      await context.route("**/*", (route: Route) => {
        const request = route.request();
        const url = request.url();
        if (url.startsWith("data:")) {
          void route.continue();
          return;
        }
        // Chrome itself asks for /favicon.ico when a page names no icon.  That is
        // browser chrome, not page content: answer 404 without recording it.
        // (An explicit <link rel=icon> to another URL is still audited.)
        if (url === `${AUDIT_ORIGIN}/favicon.ico`) {
          void route.fulfill({ status: 404, body: "" });
          return;
        }
        const current = active;
        requests += 1;
        if (current === undefined || requests > current.maxRequests) {
          rejected.add(url.slice(0, 240));
          void route.abort("blockedbyclient");
          return;
        }
        void current.resolve(url).then(
          (resolution) => {
            if (resolution.kind === "serve") {
              return route.fulfill({ status: resolution.status, contentType: resolution.contentType, body: Buffer.from(resolution.body) });
            }
            rejected.add(url.slice(0, 240));
            return route.abort("blockedbyclient");
          },
          () => route.abort("failed"),
        );
      });
      return {
        async probeRoute(request) {
          active = request;
          rejected = new Set();
          requests = 0;
          const perViewport: { context: string; width: number; height: number; result: ProbeResult }[] = [];
          let error: string | undefined;
          try {
            let firstProbe = true;
            for (const context of request.contexts) {
              await page.emulateMedia({ colorScheme: context.theme });
              const firstViewport = context.viewports[0];
              if (firstViewport === undefined) continue;
              await page.setViewportSize(firstViewport);
              const response = await page.goto(request.url, { waitUntil: "load", timeout: request.navigationTimeoutMs });
              if (response === null || !response.ok()) throw new Error(`navigation status ${response?.status() ?? "none"} in ${context.id}`);
              for (const viewport of context.viewports) {
                await page.setViewportSize(viewport);
                const stateMatches = await page.evaluate(({ theme, orientation }) => ({
                  theme: window.matchMedia(`(prefers-color-scheme: ${theme})`).matches,
                  orientation: window.matchMedia(`(orientation: ${orientation})`).matches,
                }), context);
                if (!stateMatches.theme || !stateMatches.orientation) throw new Error(`browser state mismatch for ${context.id} at ${viewport.width}x${viewport.height}`);
                const result = (await withTimeout(page.evaluate(buildProbeExpression(request.probeOptionsFor(viewport.width, firstProbe))), request.navigationTimeoutMs, "probe timed out")) as ProbeResult;
                perViewport.push({ context: context.id, width: viewport.width, height: viewport.height, result });
                firstProbe = false;
              }
            }
          } catch (caught) {
            error = String(caught instanceof Error ? caught.message : caught).slice(0, 300);
          }
          active = undefined;
          return { perViewport, rejectedRequests: [...rejected], ...(error === undefined ? {} : { error }) };
        },
        async close() {
          await context.close();
        },
      };
    },
    async close() {
      await browser.close();
    },
  };
}

function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  let timer: NodeJS.Timeout | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

// ---------------------------------------------------------------------------
// Command line
// ---------------------------------------------------------------------------

export interface CliOptions {
  readonly mounts: MountConfig[];
  readonly out: string;
  readonly bounds: Partial<Bounds>;
  readonly allowMissingManifest: boolean;
}

export const USAGE = `usage: responsive-audit [options] <dest>=<dist-dir> [<dest>=<dist-dir> ...]
  <dest>=<dir>               publish <dir> at /coding-adventures/<dest>/ ("=<dir>" or "<dir>" = site root)
  --manifest <dest>=<path>   reconcile that mount against this deploy manifest
  --allow-missing-manifest   do not treat an absent manifest as INCOMPLETE
  --out <path>               report path (default dist/.forme-responsive-report.json)
  --concurrency <n>  --max-routes <n>  --max-ms <n>
environment: CHROME_PATH (required)  exit: 0 PASS, 1 FAIL, 2 INCOMPLETE, 3 usage error`;

function positiveInt(flag: string, value: string | undefined): number {
  const n = Number(value);
  if (value === undefined || !Number.isInteger(n) || n < 1) throw new Error(`${flag} needs a positive integer`);
  return n;
}

export function parseArgs(argv: readonly string[]): CliOptions {
  const manifests = new Map<string, string>();
  const positional: string[] = [];
  const bounds: { -readonly [K in keyof Bounds]?: Bounds[K] } = {};
  let out = "dist/.forme-responsive-report.json";
  let allowMissingManifest = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]!;
    if (arg === "--") continue;
    else if (arg === "--out") out = argv[++i] ?? "";
    else if (arg === "--allow-missing-manifest") allowMissingManifest = true;
    else if (arg === "--concurrency") bounds.concurrency = positiveInt(arg, argv[++i]);
    else if (arg === "--max-routes") bounds.maxRoutes = positiveInt(arg, argv[++i]);
    else if (arg === "--max-ms") bounds.maxTotalMs = positiveInt(arg, argv[++i]);
    else if (arg === "--manifest") {
      const spec = argv[++i] ?? "";
      const eq = spec.indexOf("=");
      if (eq < 0) throw new Error("--manifest needs <dest>=<path>");
      manifests.set(spec.slice(0, eq).replace(/^\/+|\/+$/g, ""), spec.slice(eq + 1));
    } else if (arg.startsWith("--")) throw new Error(`unknown option ${arg}`);
    else positional.push(arg);
  }
  if (out === "") throw new Error("--out needs a path");
  if (positional.length === 0) throw new Error("at least one <dest>=<dir> mount is required");
  const mounts: MountConfig[] = positional.map((spec) => {
    const eq = spec.indexOf("=");
    const dest = (eq < 0 ? "" : spec.slice(0, eq)).replace(/^\/+|\/+$/g, "");
    const dir = eq < 0 ? spec : spec.slice(eq + 1);
    if (dir === "") throw new Error(`mount ${JSON.stringify(spec)} has no directory`);
    const manifest = manifests.get(dest);
    return manifest === undefined ? { dir, dest } : { dir, dest, manifest };
  });
  for (const dest of manifests.keys()) {
    if (!mounts.some((mount) => mount.dest === dest)) throw new Error(`--manifest names unknown mount ${JSON.stringify(dest)}`);
  }
  return { mounts, out, bounds, allowMissingManifest };
}

export function exitCodeFor(verdict: Report["verdict"]): number {
  return verdict === "PASS" ? 0 : verdict === "FAIL" ? 1 : 2;
}

/** One-line-per-fact console summary (the JSON file carries the detail). */
export function formatSummary(report: Report): string {
  const lines = [`PF02a responsive audit: ${report.verdict}  (${report.summary.routes} routes, ${report.widths.join("/")} px, ${report.browser?.product ?? "?"} ${report.browser?.version ?? "?"}, ${Math.round(report.elapsedMs / 1000)} s)`];
  for (const reason of report.verdictReasons) lines.push(`  - ${reason}`);
  for (const [kind, summary] of Object.entries(report.summary.byKind)) {
    const evidence = Object.entries(summary.byEvidence).map(([state, n]) => `${state}:${n}`).join(" ");
    lines.push(`  ${summary.blocking ? "blocking" : "reported"} ${kind}: ${summary.total} on ${summary.routes} route(s) [${evidence}]`);
  }
  lines.push(`  states not run: ${report.statesNotRun.map((s) => s.state).join(", ")}`);
  return lines.join("\n");
}

async function main(): Promise<number> {
  let options: CliOptions;
  try {
    options = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`${(error as Error).message}\n${USAGE}`);
    return 3;
  }
  const chromePath = process.env.CHROME_PATH;
  if (chromePath === undefined || chromePath === "" || !isAbsolute(chromePath)) {
    console.error("CHROME_PATH must name an absolute Chrome executable path; refusing to guess a browser.");
    return 3;
  }
  const host = createNodeHost();
  const driver = await createPlaywrightDriver(chromePath);
  try {
    // The application boundary is the one place native paths are interpreted:
    // turn every operator-supplied directory and manifest into an absolute path
    // here, so the core can treat them as opaque strings on every OS.
    const mounts = options.mounts.map((mount) =>
      mount.manifest === undefined ? { ...mount, dir: resolve(mount.dir) } : { ...mount, dir: resolve(mount.dir), manifest: resolve(mount.manifest) },
    );
    const report = await runAudit({ mounts, bounds: options.bounds, allowMissingManifest: options.allowMissingManifest }, host, driver);
    await host.writeReport(resolve(options.out), `${JSON.stringify(report, null, 1)}\n`);
    console.log(formatSummary(report));
    console.log(`report: ${resolve(options.out)}`);
    return exitCodeFor(report.verdict);
  } finally {
    await driver.close();
  }
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().then(
    (code) => process.exit(code),
    (error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exit(3);
    },
  );
}

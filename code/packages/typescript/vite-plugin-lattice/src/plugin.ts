/**
 * plugin.ts — Vite plugin for .lattice file transformation.
 *
 * This plugin teaches Vite how to handle `.lattice` file imports.
 *
 * === Node .ts resolution challenge ===
 *
 * This monorepo's packages use TypeScript source files as their entry points
 * (e.g., "main": "src/index.ts"). This works for Vite's client-side module
 * resolution (which uses esbuild), but NOT for Node.js server-side code.
 *
 * For the Vite dev server, plugins run in Node.js. When the plugin needs to
 * call the lattice-transpiler, it must resolve the .ts file through Vite's
 * SSR module loader (ssrLoadModule), which applies esbuild transforms.
 *
 * We resolve the transpiler path relative to this plugin's package directory,
 * using the known sibling package layout of the monorepo.
 *
 * === Two ways of delivering the CSS ===
 *
 *   vite (dev), vitest   .lattice -> JS module that appends a <style>,
 *                        so an edit can be swapped in without a reload.
 *
 *   vite build           .lattice -> empty JS module + a real .css asset
 *                        that index.html links.
 *
 * The built form is what a strict Content-Security-Policy needs: with
 * `default-src 'self'` a page may load a stylesheet file from its own origin,
 * but may not create an inline <style>.
 *
 * We emit the asset ourselves rather than handing the CSS to Vite's CSS
 * pipeline, so the file holds exactly what the Lattice compiler produced
 * (Vite's pipeline would minify and rewrite it).  The price is that `url()`
 * and `@import` paths are not rewritten: a relative one is resolved against
 * the asset directory, so the plugin warns about it.
 */

import { readFileSync } from "fs";
import { createHash } from "crypto";
import { resolve, dirname, basename, posix } from "path";
import { fileURLToPath } from "url";
import { type Plugin, type ResolvedConfig, createServer } from "vite";

const __dirname_plugin = dirname(fileURLToPath(import.meta.url));
const TRANSPILER_PATH = resolve(__dirname_plugin, "../../lattice-transpiler/src/browser.ts");

/** Key under which a built `.lattice` module carries its compiled CSS. */
const CSS_META = "latticeCss";

/** A `url()` or `@import` target that depends on where the stylesheet lives. */
const RELATIVE_REFERENCE = /(?:url\(|@import\s)\s*["']?(?!url\(|data:|https?:|\/|#|["'\s])/i;

/**
 * Options for the Lattice Vite plugin.
 */
export interface LatticePluginOptions {
  /** Emit minified CSS. Default: false */
  minified?: boolean;
  /** Indentation string. Default: "  " */
  indent?: string;

  /**
   * Narrow host-service bridges. Each defaults to the real Vite / fs /
   * console behaviour, so existing callers are unaffected; tests (and
   * hosts with their own file system or logger) inject replacements.
   */

  /** Creates the headless server used for `ssrLoadModule` in build mode. */
  createServer?: () => Promise<SsrServer>;
  /** Reads a changed `.lattice` file as UTF-8 text during HMR. */
  readFile?: (path: string) => string;
  /** Where HMR compilation failures are reported. */
  log?: { error(...args: unknown[]): void };
}

/** The part of a Vite dev server this plugin actually uses. */
export interface SsrServer {
  ssrLoadModule(path: string): Promise<Record<string, unknown>>;
  close(): Promise<void>;
}

/**
 * latticePlugin — factory function that creates the Vite plugin.
 */
export function latticePlugin(options: LatticePluginOptions = {}): Plugin {
  const { minified = false, indent = "  " } = options;
  const makeServer =
    options.createServer ??
    (() =>
      createServer({
        // This server only loads the compiler, so it gets no HMR and no
        // WebSocket: a build must not listen on a port.
        server: { middlewareMode: true, hmr: false, ws: false },
        appType: "custom",
        optimizeDeps: { noDiscovery: true },
      }) as Promise<SsrServer>);
  const readFile = options.readFile ?? ((path: string) => readFileSync(path, "utf-8"));
  const log = options.log ?? console;

  let transpile: ((source: string, opts?: { minified?: boolean; indent?: string }) => string) | null = null;
  let server: SsrServer | null = null;
  let isBuildModeServer = false;
  // Set by configResolved; stays null when the hooks are driven by hand.
  let config: ResolvedConfig | null = null;
  // Stylesheets emitted by the current build, in cascade order.
  let stylesheets: string[] = [];

  // Lazily load the browser transpiler through Vite's SSR loader. In dev
  // the plugin reuses the real dev server; in build mode it creates a
  // headless one (and closes it again in buildEnd).
  //
  // Vite transforms modules concurrently, so the promise is what gets cached:
  // two stylesheets arriving together must share one server, or the second
  // one is never closed and the build process does not exit.
  let loading: Promise<void> | null = null;
  function ensureTranspiler(): Promise<void> {
    loading ??= loadTranspiler().catch((error: unknown) => {
      loading = null; // let a later transform try again
      throw error;
    });
    return loading;
  }

  async function loadTranspiler(): Promise<void> {
    if (!server) {
      server = await makeServer();
      isBuildModeServer = true;
    }
    const mod = await server.ssrLoadModule(TRANSPILER_PATH);
    transpile = mod.transpileLatticeInBrowser as typeof transpile;
  }

  return {
    name: "vite-plugin-lattice",

    configResolved(resolved) {
      config = resolved;
    },

    configureServer(srv) {
      server = srv;
    },

    async transform(code: string, id: string) {
      if (!id.endsWith(".lattice")) return null;

      try {
        await ensureTranspiler();

        const css = transpile!(code, { minified, indent });

        if (config?.command === "build") {
          if (RELATIVE_REFERENCE.test(css)) {
            this.warn(`${id} has a relative url() or @import; it will be resolved against the asset directory`);
          }
          // No CSS in the JavaScript, and no default export: importing the
          // text of a stylesheet fails the build instead of shipping it.
          // moduleSideEffects keeps the bare import from being tree-shaken.
          return { code: "export {};\n", map: null, moduleSideEffects: true, meta: { [CSS_META]: css } };
        }

        const jsCode = `
const css = ${JSON.stringify(css)};
const style = document.createElement("style");
style.setAttribute("data-lattice", "");
style.textContent = css;
document.head.appendChild(style);
export default css;
`;
        return { code: jsCode, map: null };
      } catch (err) {
        const message = err instanceof Error ? err.message : "Lattice compilation error";
        this.error(`Lattice compilation error in ${id}: ${message}`);
      }
    },

    async handleHotUpdate(ctx) {
      if (!ctx.file.endsWith(".lattice")) return;

      const source = readFile(ctx.file);
      try {
        await ensureTranspiler();
        transpile!(source, { minified, indent });
        return ctx.modules;
      } catch {
        log.error(`[lattice] Compilation error in ${ctx.file}`);
        return [];
      }
    },
    // Emit one asset per .lattice module.  The order is the order in which the
    // modules would have run (a depth-first walk of the imports), which is the
    // order their <style> elements used to be appended in.
    generateBundle() {
      stylesheets = [];
      if (config?.command !== "build") return;

      const seen = new Set<string>();
      const visit = (id: string): void => {
        if (seen.has(id)) return;
        seen.add(id);
        const info = this.getModuleInfo(id);
        if (!info) return;
        info.importedIds.forEach(visit);
        const css: unknown = info.meta?.[CSS_META];
        if (typeof css === "string") {
          const hash = createHash("sha256").update(css).digest("hex").slice(0, 8);
          const stem = basename(id, ".lattice");
          const fileName = posix.join(config!.build.assetsDir, `${stem}-${hash}.css`);
          if (!stylesheets.includes(fileName)) {
            stylesheets.push(fileName);
            this.emitFile({ type: "asset", fileName, source: css });
          }
        }
        info.dynamicallyImportedIds.forEach(visit);
      };
      for (const id of this.getModuleIds()) {
        if (this.getModuleInfo(id)?.isEntry) visit(id);
      }
    },

    // "post" runs after Vite has added its own stylesheet links, so these go
    // last in <head>, where the injected <style> elements used to be.
    transformIndexHtml: {
      order: "post",
      handler(_html, ctx) {
        const base = config?.base ?? "/";
        const relative = base === "" || base === "./";
        return stylesheets.map((fileName) => ({
          tag: "link",
          attrs: {
            rel: "stylesheet",
            "data-lattice": true,
            href: relative
              ? `./${posix.relative(posix.dirname(ctx.path), `/${fileName}`)}`
              : `${base}${fileName}`,
          },
          injectTo: "head" as const,
        }));
      },
    },

    async buildEnd() {
      if (isBuildModeServer && server) {
        await server.close();
        // A watch build or a second environment starts again from nothing.
        server = null;
        isBuildModeServer = false;
        transpile = null;
        loading = null;
      }
    }
  };
}

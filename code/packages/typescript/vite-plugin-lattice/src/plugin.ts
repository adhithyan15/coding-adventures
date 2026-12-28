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
 */

import { readFileSync } from "fs";
import { resolve, dirname } from "path";
import { fileURLToPath } from "url";
import { type Plugin, createServer } from "vite";

const __dirname_plugin = dirname(fileURLToPath(import.meta.url));
const TRANSPILER_PATH = resolve(__dirname_plugin, "../../lattice-transpiler/src/browser.ts");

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

  // Lazily load the browser transpiler through Vite's SSR loader. In dev
  // the plugin reuses the real dev server; in build mode it creates a
  // headless one (and closes it again in buildEnd).
  async function ensureTranspiler(): Promise<void> {
    if (transpile) return;
    if (!server) {
      server = await makeServer();
      isBuildModeServer = true;
    }
    const mod = await server.ssrLoadModule(TRANSPILER_PATH);
    transpile = mod.transpileLatticeInBrowser as typeof transpile;
  }

  return {
    name: "vite-plugin-lattice",

    configureServer(srv) {
      server = srv;
    },

    async transform(code: string, id: string) {
      if (!id.endsWith(".lattice")) return null;

      try {
        await ensureTranspiler();

        const css = transpile!(code, { minified, indent });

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
    async buildEnd() {
      if (isBuildModeServer && server) {
        await server.close();
      }
    }
  };
}

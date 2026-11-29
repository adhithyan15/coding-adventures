/**
 * main.ts — Electron main process for the Engram desktop app.
 *
 * === Architecture ===
 *
 * This package is a thin wrapper around the engram-app web app.
 * The renderer is a plain React + Vite SPA — it has no Electron
 * dependencies and runs identically in a browser or here.
 *
 * At build time, the BUILD script copies or references engram-app's compiled
 * output into renderer/ inside this package. electron-builder then bundles
 * renderer/ alongside the compiled main process.
 *
 * === Development workflow ===
 *
 * 1. In engram-app/:  npm run dev      → starts Vite dev server on :5173
 * 2. In this dir:     npm run build    → compiles main.ts → dist-electron/
 * 3. In this dir:     npm run dev      → launches Electron, loads :5173
 *
 * === Security model ===
 *
 * nodeIntegration: false
 *   The renderer (React app) cannot access Node.js APIs. A malicious page
 *   cannot read the filesystem or spawn processes.
 *
 * contextIsolation: true
 *   Electron's internal APIs are isolated from the renderer's JS context.
 *   Any future IPC bridge must go through a preload script + contextBridge.
 *
 * === Lifecycle truth table ===
 *
 * | Event               | Condition                   | Action              |
 * |---------------------|-----------------------------|---------------------|
 * | app.whenReady()     | startup completes           | createWindow()      |
 * | app "activate"      | getAllWindows().length == 0 | createWindow()      |
 * | app "activate"      | getAllWindows().length > 0  | no-op               |
 * | "window-all-closed" | platform !== "darwin"       | app.quit()          |
 * | "window-all-closed" | platform === "darwin"       | stay open (macOS)   |
 */

import { app, BrowserWindow } from "electron";
import path from "path";

export interface BrowserWindowSecurityOptions {
  readonly width: number;
  readonly height: number;
  readonly title: string;
  readonly webPreferences: {
    readonly nodeIntegration: false;
    readonly contextIsolation: true;
  };
}

export interface WindowLike {
  loadURL(url: string): unknown;
  loadFile(filePath: string): unknown;
}

export interface BrowserWindowConstructorLike {
  new (options: BrowserWindowSecurityOptions): WindowLike;
  getAllWindows(): ReadonlyArray<unknown>;
}

export interface AppLike {
  whenReady(): Promise<void>;
  on(event: "activate" | "window-all-closed", listener: () => void): unknown;
  quit(): void;
}

/**
 * Default window dimensions and hardened webPreferences shared by every
 * BrowserWindow created for Engram.
 */
export const DEFAULT_WINDOW_OPTIONS: BrowserWindowSecurityOptions = {
  width: 1024,
  height: 768,
  title: "Engram",
  webPreferences: {
    nodeIntegration: false,
    contextIsolation: true,
  },
};

/**
 * Resolve the production HTML entry point relative to the compiled
 * `dist-electron/` directory (`../renderer/index.html`).
 */
export function rendererIndexPath(baseDir: string = __dirname): string {
  return path.join(baseDir, "../renderer/index.html");
}

/**
 * Create the primary Engram desktop window and load either the Vite dev
 * server (`VITE_DEV_SERVER_URL`) or the bundled production `renderer/index.html`.
 */
export function createWindow(
  BrowserWindowCtor: BrowserWindowConstructorLike = BrowserWindow,
  env: NodeJS.ProcessEnv = process.env,
  baseDir: string = __dirname,
): WindowLike {
  const win = new BrowserWindowCtor(DEFAULT_WINDOW_OPTIONS);

  if (env.VITE_DEV_SERVER_URL) {
    // Development: load from Vite dev server for hot module replacement.
    win.loadURL(env.VITE_DEV_SERVER_URL);
  } else {
    // Production: load the pre-built web app from renderer/.
    // renderer/ is populated by the BUILD step before electron-builder runs.
    // __dirname resolves to dist-electron/ at runtime, so ../renderer/ is correct.
    win.loadFile(rendererIndexPath(baseDir));
  }

  return win;
}

/**
 * Wire Electron application lifecycle events to window creation and shutdown.
 * Extracted with explicit collaborators so unit tests can verify every branch
 * in plain Node without launching an Electron GUI process.
 */
export function registerAppLifecycle(
  electronApp: AppLike = app,
  BrowserWindowCtor: BrowserWindowConstructorLike = BrowserWindow,
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env,
  baseDir: string = __dirname,
): void {
  electronApp.whenReady().then(() => {
    createWindow(BrowserWindowCtor, env, baseDir);
  });

  // macOS: re-open window when clicking the dock icon with no open windows.
  electronApp.on("activate", () => {
    if (BrowserWindowCtor.getAllWindows().length === 0) {
      createWindow(BrowserWindowCtor, env, baseDir);
    }
  });

  // Windows / Linux: quit when the last window closes.
  electronApp.on("window-all-closed", () => {
    if (platform !== "darwin") {
      electronApp.quit();
    }
  });
}

// Guard auto-registration so plain Node processes (for example unit tests
// requiring dist-electron/main.js, where `require("electron")` resolves to the
// binary path string instead of the Electron runtime API) do not fail at import.
if (app && typeof app.whenReady === "function") {
  registerAppLifecycle();
}

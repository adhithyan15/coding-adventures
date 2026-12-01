// main.test.mjs — unit tests for the compiled Electron main process wrapper.
//
// Exercises dist-electron/main.js directly in plain Node without launching an
// Electron GUI or triggering node_modules/electron's binary downloader.

import assert from "node:assert/strict";
import Module, { createRequire } from "node:module";
import path from "node:path";
import test from "node:test";

const require = createRequire(import.meta.url);
const mainModulePath = require.resolve("../dist-electron/main.js");

function loadMainWithElectronMock(electronMock) {
  delete require.cache[mainModulePath];
  const originalLoad = Module._load;
  Module._load = function patchedLoad(request, parent, isMain) {
    if (request === "electron") {
      return electronMock;
    }
    return originalLoad.call(this, request, parent, isMain);
  };
  try {
    return require(mainModulePath);
  } finally {
    Module._load = originalLoad;
  }
}

const mainModule = loadMainWithElectronMock(
  "/mock/node_modules/electron/dist/electron",
);

function createFakeBrowserWindow(initialWindows = []) {
  const created = [];
  class FakeBrowserWindow {
    constructor(options) {
      this.options = options;
      this.loadedURL = null;
      this.loadedFile = null;
      created.push(this);
    }
    loadURL(url) {
      this.loadedURL = url;
    }
    loadFile(filePath) {
      this.loadedFile = filePath;
    }
    static getAllWindows() {
      return initialWindows.length > 0 ? initialWindows : created;
    }
  }
  return { FakeBrowserWindow, created };
}

function createFakeApp() {
  const listeners = new Map();
  let quitCalls = 0;
  let readyResolve = null;
  const readyPromise = new Promise((resolve) => {
    readyResolve = resolve;
  });

  return {
    app: {
      whenReady() {
        return readyPromise;
      },
      on(event, handler) {
        listeners.set(event, handler);
      },
      quit() {
        quitCalls += 1;
      },
    },
    emit(event) {
      const handler = listeners.get(event);
      assert.ok(handler, `expected listener for ${event}`);
      handler();
    },
    resolveReady() {
      readyResolve();
      return readyPromise;
    },
    getQuitCalls() {
      return quitCalls;
    },
  };
}

test("DEFAULT_WINDOW_OPTIONS enforces nodeIntegration=false and contextIsolation=true", () => {
  assert.deepEqual(mainModule.DEFAULT_WINDOW_OPTIONS, {
    width: 1024,
    height: 768,
    title: "Engram",
    webPreferences: {
      nodeIntegration: false,
      contextIsolation: true,
    },
  });
});

test("rendererIndexPath resolves ../renderer/index.html relative to baseDir", () => {
  const baseDir = path.join("/tmp", "engram-electron", "dist-electron");
  assert.equal(
    mainModule.rendererIndexPath(baseDir),
    path.join(baseDir, "../renderer/index.html"),
  );
  assert.ok(mainModule.rendererIndexPath().endsWith(path.join("renderer", "index.html")));
});

test("createWindow loads VITE_DEV_SERVER_URL in dev mode", () => {
  const { FakeBrowserWindow, created } = createFakeBrowserWindow();
  const win = mainModule.createWindow(
    FakeBrowserWindow,
    { VITE_DEV_SERVER_URL: "http://localhost:5173/" },
    "/app/dist-electron",
  );

  assert.equal(created.length, 1);
  assert.deepEqual(win.options, mainModule.DEFAULT_WINDOW_OPTIONS);
  assert.equal(win.loadedURL, "http://localhost:5173/");
  assert.equal(win.loadedFile, null);
});

test("createWindow loads renderer/index.html in production mode", () => {
  const { FakeBrowserWindow, created } = createFakeBrowserWindow();
  const baseDir = path.join("/app", "dist-electron");
  const win = mainModule.createWindow(FakeBrowserWindow, {}, baseDir);

  assert.equal(created.length, 1);
  assert.equal(win.loadedURL, null);
  assert.equal(win.loadedFile, path.join(baseDir, "../renderer/index.html"));
});

test("registerAppLifecycle creates a window on ready and on activate only when none exist", async () => {
  const fakeApp = createFakeApp();
  const { FakeBrowserWindow, created } = createFakeBrowserWindow();

  mainModule.registerAppLifecycle(fakeApp.app, FakeBrowserWindow, "darwin", {}, "/app/dist-electron");
  assert.equal(created.length, 0);

  // activate before any window exists opens one
  fakeApp.emit("activate");
  assert.equal(created.length, 1);

  // activate when a window already exists does not open another
  fakeApp.emit("activate");
  assert.equal(created.length, 1);

  // whenReady opens a window
  await fakeApp.resolveReady();
  await Promise.resolve();
  assert.equal(created.length, 2);

  // window-all-closed on macOS does not quit
  fakeApp.emit("window-all-closed");
  assert.equal(fakeApp.getQuitCalls(), 0);
});

test("registerAppLifecycle quits on window-all-closed on Windows and Linux", () => {
  for (const platform of ["win32", "linux"]) {
    const fakeApp = createFakeApp();
    const { FakeBrowserWindow } = createFakeBrowserWindow();
    mainModule.registerAppLifecycle(fakeApp.app, FakeBrowserWindow, platform, {}, "/app/dist-electron");

    fakeApp.emit("window-all-closed");
    assert.equal(fakeApp.getQuitCalls(), 1, `expected app.quit() on ${platform}`);
  }
});

test("auto-registers lifecycle handlers when imported inside an Electron runtime", async () => {
  const fakeApp = createFakeApp();
  const { FakeBrowserWindow, created } = createFakeBrowserWindow();
  loadMainWithElectronMock({
    app: fakeApp.app,
    BrowserWindow: FakeBrowserWindow,
  });

  await fakeApp.resolveReady();
  await Promise.resolve();
  assert.equal(created.length, 1);
});

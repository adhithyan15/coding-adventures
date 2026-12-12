/**
 * setup.mjs — Preload module for `node --import=./test/setup.mjs --test`.
 *
 * Performs two setup tasks once per test worker before any test module loads:
 *   1. Registers `loader.mjs` so TypeScript/TSX/JSON sources and workspace
 *      `file:` dependencies resolve and transpile cleanly.
 *   2. Installs a lightweight JSDOM browser environment (`window`, `document`,
 *      DOM constructors, `crypto`) onto `globalThis` for React component tests
 *      and `@coding-adventures/uuid` v7() (`crypto.getRandomValues`).
 */

import { register } from "node:module";
import { webcrypto } from "node:crypto";
import { JSDOM } from "jsdom";

const appPkgJsonUrl = new URL("../package.json", import.meta.url).href;
register("./loader.mjs", import.meta.url, {
  data: { appPkgJsonUrl },
});

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost/",
});

function installGlobal(name, value) {
  const existing = Object.getOwnPropertyDescriptor(globalThis, name);
  if (existing && !existing.configurable) {
    return;
  }
  Object.defineProperty(globalThis, name, {
    value,
    writable: true,
    configurable: true,
  });
}

const domGlobals = [
  "window",
  "document",
  "navigator",
  "location",
  "history",
  "HTMLElement",
  "HTMLInputElement",
  "HTMLTextAreaElement",
  "HTMLButtonElement",
  "HTMLSelectElement",
  "Element",
  "Node",
  "Text",
  "Comment",
  "DocumentFragment",
  "Event",
  "CustomEvent",
  "MouseEvent",
  "KeyboardEvent",
  "FocusEvent",
  "InputEvent",
  "MutationObserver",
  "getComputedStyle",
  "requestAnimationFrame",
  "cancelAnimationFrame",
  "matchMedia",
  "localStorage",
  "sessionStorage",
];

installGlobal("window", dom.window);
for (const key of domGlobals) {
  if (key === "window") continue;
  if (key in dom.window) {
    installGlobal(key, dom.window[key]);
  }
}

installGlobal("crypto", webcrypto);
installGlobal("IS_REACT_ACT_ENVIRONMENT", true);

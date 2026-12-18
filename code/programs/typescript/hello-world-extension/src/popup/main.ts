/**
 * Popup entry point (application boundary)
 * ========================================
 *
 * This is the only popup module that touches the browser DOM and the real
 * `chrome` / `browser` globals.  It wires them into the pure `initPopup`
 * function from `popup.ts`, which is what the tests exercise with fakes.
 *
 * `popup.html` loads this file, so Vite bundles it into `popup.js`.
 */

import { selectBrowserAPI } from "../lib/select-api";
import { initPopup } from "./popup";

// Wait for the DOM to be fully loaded before running our code.
// This ensures all HTML elements exist when we try to access them.
document.addEventListener("DOMContentLoaded", () => {
  initPopup(document.getElementById("browser-info"), () =>
    selectBrowserAPI(globalThis as Record<string, unknown>),
  );
});

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { initPopup, type InfoTarget } from "../src/popup/popup.js";
import { selectBrowserAPI } from "../src/lib/select-api.js";
import type { BrowserAPI } from "../src/lib/browser-api.js";

/**
 * Popup Tests
 * ===========
 *
 * The popup logic takes its two collaborators as parameters instead of
 * reaching for ambient globals:
 *
 * 1. **The DOM element** — an `InfoTarget` (anything with a `textContent`).
 *    Tests pass a plain object; the real `<p id="browser-info">` is handed in
 *    by `main.ts`.
 *
 * 2. **The browser API** — a resolver function.  Tests pass a function that
 *    returns a fake API (or throws); `main.ts` passes a resolver over the
 *    real `browser` / `chrome` globals.
 *
 * We test the same scenarios as before:
 * - Chrome environment (chrome-shaped API)
 * - Firefox environment (browser-shaped API)
 * - Outside extension context (resolver throws -> graceful fallback)
 * - Missing DOM element (defensive coding -> no crash)
 * - Both globals present: `browser` wins (`selectBrowserAPI`)
 */

/** Build a fake extension API whose manifest has the given identity. */
function fakeApi(name: string, version: string): BrowserAPI {
  return {
    runtime: {
      getManifest: () => ({ name, version }),
      onInstalled: { addListener: () => {} },
    },
  };
}

function freshInfo(): InfoTarget {
  return { textContent: "" };
}

describe("initPopup", () => {
  it("displays extension info when Chrome API is available", () => {
    const info = freshInfo();
    // Simulate Chrome: only the `chrome` global exists.
    initPopup(info, () => selectBrowserAPI({ chrome: fakeApi("Hello World", "0.1.0") }));
    expect(info.textContent).toBe("Running Hello World v0.1.0");
  });

  it("displays extension info when Firefox API is available", () => {
    const info = freshInfo();
    // Simulate Firefox: only the `browser` global exists.
    initPopup(info, () => selectBrowserAPI({ browser: fakeApi("Hello World", "0.1.0") }));
    expect(info.textContent).toBe("Running Hello World v0.1.0");
  });

  it("shows fallback message when outside extension context", () => {
    const info = freshInfo();
    // No API in scope: selectBrowserAPI throws, initPopup falls back.
    initPopup(info, () => selectBrowserAPI({}));
    expect(info.textContent).toBe("Running outside extension context");
  });

  it("does not crash when browser-info element is missing", () => {
    // popup.html had no #browser-info element, so main.ts passes null.
    expect(() => initPopup(null, () => fakeApi("Hello World", "0.1.0"))).not.toThrow();
  });

  it("prefers browser API over chrome API", () => {
    const info = freshInfo();
    // Simulate Firefox, which defines both globals.
    initPopup(info, () =>
      selectBrowserAPI({
        browser: fakeApi("Firefox Version", "2.0.0"),
        chrome: fakeApi("Chrome Version", "1.0.0"),
      }),
    );
    expect(info.textContent).toBe("Running Firefox Version v2.0.0");
  });
});

describe("selectBrowserAPI", () => {
  it("ignores non-object values for the globals", () => {
    const chrome = fakeApi("Chrome Version", "1.0.0");
    expect(selectBrowserAPI({ browser: "nope", chrome })).toBe(chrome);
  });

  it("throws when neither global is an object", () => {
    expect(() => selectBrowserAPI({ browser: 1, chrome: null })).toThrow();
  });
});

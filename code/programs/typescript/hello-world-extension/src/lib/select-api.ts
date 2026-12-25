/**
 * Choosing between `browser` and `chrome`
 * =======================================
 *
 * The toolkit's `getBrowserAPI()` reads `globalThis` directly.  This module
 * holds the same precedence rule as a pure function over an explicit scope
 * object, so it can be tested by passing a plain object instead of mutating
 * real globals.
 *
 * Firefox and Safari define both `browser` and `chrome`; `browser` is the
 * canonical promise-based API, so it wins.  Chrome defines only `chrome`.
 */

import type { BrowserAPI } from "./browser-api";

/** The two globals an extension host may provide. */
export interface ApiScope {
  browser?: unknown;
  chrome?: unknown;
}

/** Return the extension API found in `scope`, or throw when there is none. */
export function selectBrowserAPI(scope: ApiScope): BrowserAPI {
  if (scope.browser && typeof scope.browser === "object") {
    return scope.browser as BrowserAPI;
  }
  if (scope.chrome && typeof scope.chrome === "object") {
    return scope.chrome as BrowserAPI;
  }
  throw new Error("No browser extension API found.");
}

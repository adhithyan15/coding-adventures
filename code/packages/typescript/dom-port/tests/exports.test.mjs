// CWE-20: the selector internals trust their arguments (a checked budget, a
// well-formed element), so the package does not offer them to callers.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import * as api from "@coding-adventures/dom-port";

describe("CWE-20: selector internals are not part of the package", () => {
  it("parseSelector, matches and the path matcher are not exported", () => {
    for (const name of ["parseSelector", "matches", "createPathMatcher", "splitClasses", "checkDomBudget"]) {
      assert.equal(name in api, false, name);
    }
  });

  it("the module behind them cannot be imported by path", async () => {
    await assert.rejects(import("@coding-adventures/dom-port/dist/selector.js"), {
      code: "ERR_PACKAGE_PATH_NOT_EXPORTED",
    });
  });

  it("negative control: the public entry points are there", () => {
    assert.equal(typeof api.createRecordingDom, "function");
    assert.equal(typeof api.createDomBudget, "function");
  });
});

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import * as api from "../src/index.ts";

describe("the public surface", () => {
  it("exports the runner's entry points and error classes", () => {
    for (const name of ["main", "loadCorpus", "parseBinding", "resolveExports", "Subject", "SubjectFailure", "buildManifest", "frameSources", "sourceDigest", "validateManifest", "execute", "prepare", "outcomePassed"]) {
      expect(typeof (api as Record<string, unknown>)[name]).toBe("function");
    }
    expect(new api.CorpusError("c", "m") instanceof api.LaneError).toBe(true);
    expect(new api.BindingError("c", "m") instanceof api.LaneError).toBe(true);
    expect(new api.UsageError("c", "m").code).toBe("c");
    expect(api.VERSION).toBe("0.1.0");
  });
});

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { VERSION } from "../src/index.js";

describe("wasm-runtime", () => {
  it("has a version", () => {
    expect(VERSION).toBe("0.1.0");
  });
});

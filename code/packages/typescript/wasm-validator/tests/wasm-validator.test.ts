import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { VERSION } from "../src/index.js";

describe("wasm-validator", () => {
  it("exports VERSION 0.1.0", () => {
    expect(VERSION).toBe("0.1.0");
  });
});

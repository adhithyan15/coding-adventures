import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { needsBuild, npmBuildInvocation, npmCiInvocation } from "../local-deps.mjs";

describe("local dependency npm invocation", () => {
  it("runs npm's JavaScript CLI through Node on Windows", () => {
    expect(
      npmCiInvocation({
        platform: "win32",
        nodeExecutable: "C:\\Program Files\\nodejs\\node.exe",
        npmExecutable: "C:\\Program Files\\nodejs\\node_modules\\npm\\bin\\npm-cli.js",
      }),
    ).toEqual({
      executable: "C:\\Program Files\\nodejs\\node.exe",
      args: [
        "C:\\Program Files\\nodejs\\node_modules\\npm\\bin\\npm-cli.js",
        "ci",
        "--silent",
      ],
    });
  });

  it("keeps the direct executable and fixed argv on POSIX", () => {
    expect(npmCiInvocation({ platform: "linux" })).toEqual({
      executable: "npm",
      args: ["ci", "--silent"],
    });
  });

  it("fails closed when Windows has no shell-free npm CLI path", () => {
    expect(() =>
      npmCiInvocation({
        platform: "win32",
        nodeExecutable: "node.exe",
        npmExecutable: "",
      }),
    ).toThrow(/npm_execpath is required.*without a shell on Windows/);
  });
});

describe("building a sibling that ships compiled output", () => {
  it("uses the same shell-free shape as the install, for `run build`", () => {
    expect(npmBuildInvocation({ platform: "linux" })).toEqual({
      executable: "npm",
      args: ["run", "build", "--silent"],
    });
    expect(
      npmBuildInvocation({ platform: "win32", nodeExecutable: "node.exe", npmExecutable: "npm-cli.js" }),
    ).toEqual({ executable: "node.exe", args: ["npm-cli.js", "run", "build", "--silent"] });
  });

  it("builds only a package whose dist/ entry point is missing", () => {
    const root = mkdtempSync(join(tmpdir(), "local-deps-"));
    try {
      const write = (main) =>
        writeFileSync(join(root, "package.json"), JSON.stringify(main === undefined ? {} : { main }));
      write("src/index.ts");
      expect(needsBuild(root)).toBe(false);
      write(undefined);
      expect(needsBuild(root)).toBe(false);
      write("dist/index.js");
      expect(needsBuild(root)).toBe(true);
      mkdirSync(join(root, "dist"));
      writeFileSync(join(root, "dist", "index.js"), "");
      expect(needsBuild(root)).toBe(false);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  generateElectronWrapper,
  generateVisualizationApp,
  parseCommand,
  runCli,
} from "../src/index.js";

const tempDirs: string[] = [];
const originalCwd = process.cwd();

function makeRepoRoot(): string {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), "web-app-scaffold-generator-"));
  tempDirs.push(repoRoot);
  fs.mkdirSync(path.join(repoRoot, ".github", "workflows"), { recursive: true });
  fs.mkdirSync(path.join(repoRoot, "code", "programs", "typescript"), { recursive: true });
  return repoRoot;
}

afterEach(() => {
  process.chdir(originalCwd);
  for (const tempDir of tempDirs.splice(0)) {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
});

describe("parseCommand", () => {
  it("parses a visualization command", () => {
    const command = parseCommand([
      "code39-visualizer",
      "--template",
      "visualization",
      "--pages-slug",
      "code39",
      "--package-deps",
      "code39,draw-instructions-svg",
    ]);

    expect(command.template).toBe("visualization");
    expect(command.pagesSlug).toBe("code39");
    expect(command.packageDeps).toEqual(["code39", "draw-instructions-svg"]);
  });

  it("allows electron-wrapper parsing before renderer validation", () => {
    const command = parseCommand(["code39-desktop", "--template", "electron-wrapper"]);

    expect(command.template).toBe("electron-wrapper");
    expect(command.rendererApp).toBeUndefined();
  });

  it("rejects missing option values", () => {
    expect(() => parseCommand(["code39-visualizer", "--template"])).toThrowError(
      "missing value for --template",
    );
  });

  it("rejects unknown templates", () => {
    expect(() => parseCommand(["code39-visualizer", "--template", "storybook"])).toThrowError(
      'unknown template "storybook"',
    );
  });
});

describe("generateVisualizationApp", () => {
  it("creates a renderer app and deploy workflow", async () => {
    const repoRoot = makeRepoRoot();

    await generateVisualizationApp({
      repoRoot,
      name: "code39-visualizer",
      description: "Interactive Code 39 barcode visualizer",
      pagesSlug: "code39",
      packageDeps: ["code39", "draw-instructions-svg"],
    });

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-visualizer");
    const packageJson = fs.readFileSync(path.join(appRoot, "package.json"), "utf8");
    const build = fs.readFileSync(path.join(appRoot, "BUILD"), "utf8");
    const main = fs.readFileSync(path.join(appRoot, "src", "main.tsx"), "utf8");
    const lattice = fs.readFileSync(path.join(appRoot, "src", "styles", "app.lattice"), "utf8");
    const viteConfig = fs.readFileSync(path.join(appRoot, "vite.config.ts"), "utf8");
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-code39.yml"), "utf8");

    expect(packageJson).toContain(`"@coding-adventures/code39": "file:../../../packages/typescript/code39"`);
    expect(packageJson).toContain(`"@coding-adventures/draw-instructions-svg": "file:../../../packages/typescript/draw-instructions-svg"`);
    expect(main).toContain(`import "./styles/app.lattice";`);
    expect(lattice).toContain(`@mixin panel-surface`);
    expect(build).toContain("cd ../../../packages/typescript/lattice-transpiler && npm ci");
    expect(build).toContain("cd ../../../packages/typescript/code39 && npm ci");
    expect(viteConfig).toContain('base: "/coding-adventures/code39/"');
    expect(workflow).toContain('destination_dir: code39');
    expect(workflow).toContain('code/programs/typescript/code39-visualizer/**');
    expect(workflow).toContain('code/packages/typescript/lattice-transpiler/**');
    expect(workflow).toContain('uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1');
    expect(workflow).toContain('uses: actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1');
  });

  it("emits the node:test + test-bootstrap layout and no Vitest/Jest", async () => {
    const repoRoot = makeRepoRoot();

    await generateVisualizationApp({
      repoRoot,
      name: "code39-visualizer",
      description: "Interactive Code 39 barcode visualizer",
      pagesSlug: "code39",
      packageDeps: ["code39"],
    });

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-visualizer");
    const read = (...parts: string[]): string => fs.readFileSync(path.join(appRoot, ...parts), "utf8");
    const pkg = JSON.parse(read("package.json"));
    const testScript =
      "node --test --experimental-transform-types --import ./tests/resolve-ts.mjs " +
      "--experimental-test-coverage --test-coverage-include=src/** " +
      "--test-coverage-exclude=tests/** --test-coverage-lines=80 tests/*.test.ts";

    expect(pkg.scripts.test).toBe(testScript);
    expect(pkg.scripts["test:coverage"]).toBe(testScript);
    expect(pkg.devDependencies["@coding-adventures/test-bootstrap"]).toBe(
      "file:../../../packages/typescript/test-bootstrap",
    );

    for (const file of ["BUILD", "BUILD_windows"]) {
      const build = read(file);
      expect(build.startsWith("# build-tool: deps=typescript/test-bootstrap\n")).toBe(true);
      expect(build).toContain("npm ci --prefix ../../../packages/typescript/test-bootstrap --silent");
      expect(build.indexOf("npm run build --prefix ../../../packages/typescript/test-bootstrap")).toBeLessThan(
        build.indexOf("cd ../../../packages/typescript/lattice-transpiler"),
      );
      expect(build.trimEnd().endsWith("npm test")).toBe(true);
    }

    expect(fs.existsSync(path.join(appRoot, "vitest.config.ts"))).toBe(false);
    expect(read("tests", "resolve-ts.mjs")).toContain("ERR_MODULE_NOT_FOUND");
    expect(read("tests", "content.test.ts")).toContain('from "@coding-adventures/test-bootstrap"');
    expect(read("src", "App.tsx")).toContain("appContent()");
    expect(read("src", "content.ts")).toContain("Code39 Visualizer");

    // Negative control: no generated file may mention either legacy runner.
    const walk = (dir: string): string[] =>
      fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
        entry.isDirectory() ? walk(path.join(dir, entry.name)) : [path.join(dir, entry.name)],
      );
    const generated = [...walk(appRoot), ...walk(path.join(repoRoot, ".github"))];
    expect(generated.length).toBeGreaterThan(10);
    for (const file of generated) {
      expect(/vitest|jest|jsdom/i.test(fs.readFileSync(file, "utf8"))).toBe(false);
    }
  });
});

// ---------------------------------------------------------------------------
// Styles are compiled at build time
// ---------------------------------------------------------------------------

/** Every file under `dir`, as full paths. */
function walkFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? walkFiles(path.join(dir, entry.name)) : [path.join(dir, entry.name)],
  );
}

/** What would put the Lattice compiler back into a page. */
const RUNTIME_LATTICE = /transpileLattice|lattice-transpiler\/src\/browser|installLatticeStyles|app\.lattice\?raw/;

describe("generated app styles", () => {
  it("compiles Lattice with the Vite plugin and ships no compiler", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({
      repoRoot,
      name: "code39-visualizer",
      description: "x",
      pagesSlug: "code39",
      packageDeps: ["code39", "lexer"],
    });

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-visualizer");
    const read = (...parts: string[]): string => fs.readFileSync(path.join(appRoot, ...parts), "utf8");
    const pkg = JSON.parse(read("package.json"));

    for (const file of walkFiles(appRoot)) {
      expect(RUNTIME_LATTICE.test(fs.readFileSync(file, "utf8"))).toBe(false);
    }
    expect(read("vite.config.ts")).toContain("plugins: [latticePlugin(), react()]");
    expect(read("src", "main.tsx")).toContain(`import "./styles/app.lattice";`);
    expect(pkg.devDependencies["@coding-adventures/vite-plugin-lattice"]).toBe(
      "file:../../../packages/typescript/vite-plugin-lattice",
    );
    expect(Object.keys(pkg.dependencies).filter((name) => name.includes("lattice"))).toEqual([]);
    // The same toolchain ranges as the apps already in the repository.
    expect(pkg.devDependencies.vite).toBe("^8.4.4");
    expect(pkg.devDependencies["@vitejs/plugin-react"]).toBe("^6.0.0");

    // The build installs the plugin and its compiler leaf to root, each once.
    const installed = [...read("BUILD").matchAll(/^cd \.\.\/\.\.\/\.\.\/packages\/typescript\/(\S+) &&/gm)]
      .map((match) => match[1]!);
    expect(installed).toEqual([
      "directed-graph",
      "state-machine",
      "grammar-tools",
      "lexer",
      "parser",
      "lattice-lexer",
      "lattice-parser",
      "lattice-ast-to-css",
      "lattice-transpiler",
      "vite-plugin-lattice",
      "code39",
    ]);
  });

  it("keeps each workflow install in its own subshell", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: ["code39"] });
    await generateElectronWrapper({
      repoRoot,
      name: "a-desktop",
      description: "x",
      rendererApp: "a",
      rendererPackageDeps: [],
    });

    for (const file of ["deploy-a.yml", "release-a-desktop.yml"]) {
      const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", file), "utf8");
      expect(workflow).toMatch(/\(cd code\/packages\/typescript\/vite-plugin-lattice && npm (ci|install)/);
      // A bare `cd` would leave the shell inside the first package.
      expect(/^ {10}cd code\/packages\//m.test(workflow)).toBe(false);
    }
  });

  /** The generated deploy workflow, cut into its two jobs. */
  async function generatedDeploy() {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: ["code39"] });
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-a.yml"), "utf8");
    const [head, afterHead = ""] = workflow.split("\njobs:\n");
    const [build = "", publish = ""] = afterHead.split("\n  publish:\n");
    const app = (...parts: string[]) =>
      fs.readFileSync(path.join(repoRoot, "code", "programs", "typescript", "a", ...parts), "utf8");
    return { workflow, head: head!, build, publish, app };
  }

  it("builds with read access only, then publishes from a second job", async () => {
    const { workflow, head, build, publish } = await generatedDeploy();
    expect(head).toContain("\npermissions:\n  contents: read\n");
    expect(build).toContain("  build:\n");
    expect(build).toContain("    permissions:\n      contents: read\n");
    expect(build).not.toContain("contents: write");
    expect(build).toContain("persist-credentials: false");
    expect(publish).toContain("    needs: build\n");
    // Actions in the building job are pinned to commits.
    expect([...build.matchAll(/uses: (\S+)/g)].every((match) => /@[0-9a-f]{40}$/.test(match[1]!))).toBe(true);
    expect(publish).toContain("    permissions:\n      contents: write\n");
    expect(workflow.split("contents: write").length).toBe(2);
  });

  it("runs nothing from the repository in the job that holds the write token", async () => {
    const { publish } = await generatedDeploy();
    // The one command is the fixed guard that refuses a re-run.
    expect([...publish.matchAll(/^ +(?:- )?run:/gm)]).toHaveLength(1);
    expect(publish).toContain('if [ "${{ github.run_attempt }}" != "1" ]');
    expect(publish).not.toContain("actions/checkout");
    const uses = [...publish.matchAll(/uses: (\S+)/g)].map((match) => match[1]!);
    expect(uses).toEqual([
      "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
      "peaceiris/actions-gh-pages@84c30a85c19949d7eee79c4ff27748b70285e453",
    ]);
    expect(publish).toContain("publish_dir: site\n");
  });

  it("installs from lock files, builds, checks and uploads, in that order", async () => {
    const { workflow, build } = await generatedDeploy();
    expect(workflow).not.toContain("npm install");
    const positions = [
      "(cd code/packages/typescript/vite-plugin-lattice && npm ci --ignore-scripts)",
      "(cd code/programs/typescript/a && npm ci --ignore-scripts)",
      "npm run build",
      "cd code/programs/typescript/a\n          node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist\n",
      "uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9",
    ].map((step) => build.indexOf(step));
    expect(positions.every((position) => position >= 0)).toBe(true);
    expect([...positions].sort((a, b) => a - b)).toEqual(positions);
    expect(build).toContain("path: code/programs/typescript/a/dist\n");
  });

  it("has BUILD use npm ci only, and tells the author to commit the lock", async () => {
    const { app } = await generatedDeploy();
    for (const file of ["BUILD", "BUILD_windows"]) {
      expect(app(file)).not.toContain("npm install");
      expect(app(file)).toContain("cd ../../../programs/typescript/a && npm ci\n");
    }
    expect(app("README.md")).toContain("npm install --package-lock-only --ignore-scripts");
    expect(app("README.md")).toContain("commit `package-lock.json`");
  });

  it("checks the built app for the compiler, after building it", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: [] });
    for (const file of ["BUILD", "BUILD_windows"]) {
      const build = fs.readFileSync(path.join(repoRoot, "code", "programs", "typescript", "a", file), "utf8");
      expect(build).toContain(
        "npm run build\nnode ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist\nnpm test\n",
      );
    }
  });

  it("deploys without a persisted token or dependency install scripts", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: ["code39"] });
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-a.yml"), "utf8");

    expect(workflow).toContain("uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n          persist-credentials: false\n");
    const installs = workflow.split("\n").filter((line) => /npm (install|ci)\b/.test(line));
    expect(installs.length).toBe(12);
    expect(installs.filter((line) => !line.includes("--ignore-scripts"))).toEqual([]);
  });

  it("would notice the old runtime installer (negative control)", () => {
    expect(RUNTIME_LATTICE.test(`import { transpileLatticeInBrowser } from "x";`)).toBe(true);
    expect(RUNTIME_LATTICE.test(`import latticeSource from "./app.lattice?raw";`)).toBe(true);
    expect(RUNTIME_LATTICE.test(`import "./styles/app.lattice";`)).toBe(false);
  });
});

describe("dependency name validation", () => {
  // Dependency names are spliced into BUILD shell lines, `file:` paths and
  // workflow YAML; anything but kebab-case must be refused before writing.
  for (const bad of ["code39; rm -rf ~", "../../secrets", "a b", "$(id)"]) {
    it(`refuses visualization package dependency ${JSON.stringify(bad)}`, async () => {
      const repoRoot = makeRepoRoot();
      await expect(
        generateVisualizationApp({
          repoRoot,
          name: "code39-visualizer",
          description: "x",
          pagesSlug: "code39",
          packageDeps: [bad],
        }),
      ).rejects.toThrowError(/kebab-case/);
    });

    it(`refuses electron renderer dependency ${JSON.stringify(bad)}`, async () => {
      const repoRoot = makeRepoRoot();
      await expect(
        generateElectronWrapper({
          repoRoot,
          name: "code39-desktop",
          description: "x",
          rendererApp: "code39-visualizer",
          rendererPackageDeps: [bad],
          productName: "Code 39",
          appId: "com.codingadventures.code39",
          tagPrefix: "code39-desktop",
        }),
      ).rejects.toThrowError(/kebab-case/);
    });
  }
});

describe("generateElectronWrapper", () => {
  it("creates an Electron wrapper and release workflow", async () => {
    const repoRoot = makeRepoRoot();

    await generateElectronWrapper({
      repoRoot,
      name: "code39-desktop",
      description: "Electron wrapper for Code 39",
      rendererApp: "code39-visualizer",
      rendererPackageDeps: ["code39", "draw-instructions-svg"],
      productName: "Code 39",
      appId: "com.codingadventures.code39",
      tagPrefix: "code39-desktop",
    });

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-desktop");
    const packageJson = fs.readFileSync(path.join(appRoot, "package.json"), "utf8");
    const electronMain = fs.readFileSync(path.join(appRoot, "electron", "main.ts"), "utf8");
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "release-code39-desktop.yml"), "utf8");

    expect(packageJson).toContain(`"main": "dist-electron/main.js"`);
    const manifest = JSON.parse(packageJson);
    expect(manifest.devDependencies.electron).toBe("^43.10.1");
    expect(manifest.devDependencies["electron-builder"]).toBe("^26.15.3");
    expect(manifest.overrides).toEqual({
      "cross-spawn@>=7.0.0 <7.1.2": "^7.1.2",
      "minimatch@>=7.0.0 <11.0.10": "^11.0.10",
      "semver@>=7.0.0 <7.8.6": "^7.8.6",
      tar: "^8.0.4",
      // The nested override covers the whole subtree, so the two dependencies
      // that need the minimatch 3 API are pinned back.
      "@electron/universal": {
        minimatch: "^11.0.10",
        "@electron/asar": { minimatch: "^3.1.5" },
        "dir-compare": { minimatch: "^3.1.5" },
      },
    });
    expect(electronMain).toContain(`window.loadFile(path.join(__dirname, "../renderer/index.html"));`);
    expect(workflow).toContain(`code/programs/typescript/code39-visualizer`);
    expect(workflow).toContain(`code/programs/typescript/code39-desktop/release/*.exe`);
    expect(workflow).toContain(`tags:\n      - "code39-desktop-v[0-9]*"`);
    expect(workflow).toContain('uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1');
    expect(workflow).toContain('uses: actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1 # v7.1.0');
    expect(workflow).toContain('uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2');
    expect(workflow).toContain('uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2');
  });
});

// ---------------------------------------------------------------------------
// The generated release workflow
// ---------------------------------------------------------------------------

async function releaseWorkflow(tagPrefix = "code39-desktop"): Promise<string> {
  const repoRoot = makeRepoRoot();
  await generateElectronWrapper({
    repoRoot,
    name: "code39-desktop",
    description: "Electron wrapper for Code 39",
    rendererApp: "code39-visualizer",
    rendererPackageDeps: ["code39"],
    tagPrefix,
  });
  return fs.readFileSync(path.join(repoRoot, ".github", "workflows", `release-${tagPrefix}.yml`), "utf8");
}

/** The text of every `run:` step, block (`run: |`) or single line. */
function runScripts(workflow: string): string[] {
  const lines = workflow.split("\n");
  const scripts: string[] = [];
  for (let index = 0; index < lines.length; index += 1) {
    const match = /^( *)(?:- )?run: (.*)$/.exec(lines[index]!);
    if (match === null) continue;
    if (match[2] !== "|") {
      scripts.push(match[2]!);
      continue;
    }
    const indent = match[1]!.length + 2;
    const body: string[] = [];
    while (index + 1 < lines.length && (lines[index + 1] === "" || lines[index + 1]!.startsWith(" ".repeat(indent)))) {
      body.push(lines[(index += 1)]!.slice(indent));
    }
    scripts.push(body.join("\n"));
  }
  return scripts;
}

/**
 * Run the generated publish script under bash with a stand-in `gh` that records
 * its arguments.  `view` is what `gh release view` answers.
 */
async function publish(view: { out?: string; err?: string }, assets: string[]) {
  const script = runScripts(await releaseWorkflow()).at(-1)!;
  const work = makeRepoRoot();
  const bin = path.join(work, "bin");
  fs.mkdirSync(bin);
  fs.mkdirSync(path.join(work, "artifacts"));
  for (const asset of assets) fs.writeFileSync(path.join(work, "artifacts", asset), "x");
  fs.writeFileSync(
    path.join(bin, "gh"),
    [
      "#!/usr/bin/env bash",
      'if [ "$2" = view ]; then',
      '  if [ -n "$VIEW_ERR" ]; then echo "$VIEW_ERR" >&2; exit 1; fi',
      '  echo "$VIEW_OUT"; exit 0',
      "fi",
      'printf "%s|" "$@" >> calls; echo >> calls',
    ].join("\n"),
    { mode: 0o755 },
  );
  const result = spawnSync("bash", ["-c", script], {
    cwd: work,
    encoding: "utf8",
    env: {
      PATH: `${bin}${path.delimiter}${process.env.PATH}`,
      TMPDIR: work,
      RELEASE_TAG: "code39-desktop-v1.0.0",
      VIEW_OUT: view.out ?? "",
      VIEW_ERR: view.err ?? "",
    },
  });
  const calls = path.join(work, "calls");
  return {
    status: result.status,
    stdout: result.stdout,
    calls: fs.existsSync(calls) ? fs.readFileSync(calls, "utf8").trim().split("\n") : [],
  };
}

describe("generated release workflow", () => {
  it("uses only actions/* and never softprops", async () => {
    const workflow = await releaseWorkflow();
    const uses = [...workflow.matchAll(/uses: (\S+)/g)].map((match) => match[1]!);

    expect(/softprops/i.test(workflow)).toBe(false);
    expect(uses.length).toBeGreaterThan(3);
    expect(uses.every((use) => use.startsWith("actions/"))).toBe(true);
  });

  it("pins every action to a commit SHA", async () => {
    const uses = [...(await releaseWorkflow()).matchAll(/uses: (\S+)/g)].map((match) => match[1]!);

    expect(uses.filter((use) => !/@[0-9a-f]{40}$/.test(use))).toEqual([]);
  });

  it("installs from lock files and runs no install scripts", async () => {
    const scripts = runScripts(await releaseWorkflow()).join("\n").split("\n");
    const installs = scripts.filter((line) => /npm (install|ci)\b/.test(line));

    expect(installs.length).toBeGreaterThan(2);
    expect(installs.filter((line) => !line.includes("npm ci --ignore-scripts"))).toEqual([]);
  });

  it("gives the write token only to the job that runs no dependency code", async () => {
    const workflow = await releaseWorkflow();
    const [build, release] = workflow.split("\n  release:\n");

    expect(build).toContain("permissions:\n  contents: read");
    expect(build!.includes("contents: write")).toBe(false);
    expect(build!.includes("github.token") || build!.includes("GITHUB_TOKEN")).toBe(false);
    expect(build).toContain("persist-credentials: false");
    expect(release).toContain("permissions:\n      contents: write");
    expect(release).toContain("GH_TOKEN: ${{ github.token }}");
    expect(/npm |npx |node |actions\/checkout/.test(release!)).toBe(false);
  });

  it("never pastes an expression into a run: script", async () => {
    const scripts = runScripts(await releaseWorkflow());

    expect(scripts.length).toBeGreaterThan(5);
    expect(scripts.filter((script) => script.includes("${{"))).toEqual([]);
  });

  it("refuses a tag prefix that is not kebab-case", async () => {
    for (const bad of ['x"\n  - "*', "../../x", "$(id)"]) {
      await expect(releaseWorkflow(bad)).rejects.toThrowError(/kebab-case/);
    }
  });

  it("triggers only on version tags of its own prefix", async () => {
    const pattern = /tags:\n {6}- "(.*)"/.exec(await releaseWorkflow("code39"))![1]!;
    // GitHub's filter: "[0-9]" is a class and "*" is any run without "/".
    const tag = new RegExp(`^${pattern.replaceAll("*", "[^/]*")}$`);

    expect(pattern).toBe("code39-v[0-9]*");
    expect(tag.test("code39-v1.0.0")).toBe(true);
    expect(tag.test("code39-visualizer-v1.0.0")).toBe(false);
  });

  it("quotes the product name and app id in electron-builder.yml", async () => {
    const repoRoot = makeRepoRoot();
    const productName = 'P: "quoted" #1';
    const appId = "com.example: {a}";
    await generateElectronWrapper({
      repoRoot,
      name: "code39-desktop",
      description: "x",
      rendererApp: "code39-visualizer",
      rendererPackageDeps: [],
      productName,
      appId,
    });
    const yaml = fs.readFileSync(
      path.join(repoRoot, "code", "programs", "typescript", "code39-desktop", "electron-builder.yml"),
      "utf8",
    );

    expect(yaml).toContain(`appId: ${JSON.stringify(appId)}\nproductName: ${JSON.stringify(productName)}\n`);
  });

  for (const bad of ["P\nafterSign: ./evil.js", "P\r", "P\u2028afterSign: x", "P\u0085x", "P\u007f"]) {
    for (const field of ["productName", "appId"] as const) {
      it(`refuses ${field} ${JSON.stringify(bad)} before writing`, async () => {
        const repoRoot = makeRepoRoot();
        await expect(
          generateElectronWrapper({
            repoRoot,
            name: "code39-desktop",
            description: "x",
            rendererApp: "code39-visualizer",
            rendererPackageDeps: [],
            [field]: bad,
          }),
        ).rejects.toThrowError(/control characters/);
        expect(fs.readdirSync(path.join(repoRoot, "code", "programs", "typescript"))).toEqual([]);
      });
    }
  }

  // The publishing job runs on ubuntu-latest, so the script needs a POSIX bash.
  if (process.platform === "win32") return;

  it("creates a missing release with the files, spaces turned into dots", async () => {
    const run = await publish({ err: "release not found" }, ["Code 39-1.0.0.dmg", "latest.yml"]);

    expect(run.status).toBe(0);
    expect(run.calls).toEqual([
      "release|create|code39-desktop-v1.0.0|--verify-tag|--title|code39-desktop-v1.0.0|--notes||" +
        "artifacts/Code.39-1.0.0.dmg|artifacts/latest.yml|",
    ]);
  });

  it("replaces files on a re-run and publishes a draft", async () => {
    const published = await publish({ out: "false false" }, ["a.zip"]);
    const draft = await publish({ out: "true false" }, ["a.zip"]);
    const upload = "release|upload|code39-desktop-v1.0.0|--clobber|artifacts/a.zip|";

    expect(published.calls).toEqual([upload]);
    expect(draft.calls).toEqual([upload, "release|edit|code39-desktop-v1.0.0|--verify-tag|--draft=false|"]);
  });

  it("renames special characters that GitHub would rewrite", async () => {
    const run = await publish({ out: "false false" }, ["Code 39 (beta)+é.dmg", "App_x86-64 #2.zip."]);

    expect(run.status).toBe(0);
    expect(run.calls).toEqual([
      "release|upload|code39-desktop-v1.0.0|--clobber|artifacts/App_x86-64.2.zip|artifacts/Code.39.beta.dmg|",
    ]);
  });

  it("fails without calling gh when two files would share a name", async () => {
    for (const assets of [["a b.zip", "a.b.zip"], ["a(1).zip", "a 1.zip"]]) {
      const run = await publish({ err: "release not found" }, assets);

      expect(run.status).toBe(1);
      expect(run.stdout).toContain("two files would become the asset");
      expect(run.calls).toEqual([]);
    }
  });

  it("publishes nothing when there are no files", async () => {
    for (const view of [{ err: "release not found" }, { out: "true false" }]) {
      const run = await publish(view, []);

      expect(run.status).toBe(1);
      expect(run.stdout).toContain("no files found");
      expect(run.calls).toEqual([]);
    }
  });

  it("changes nothing for an immutable release or a failed lookup", async () => {
    for (const view of [{ out: "false true" }, { err: "HTTP 401: Bad credentials" }]) {
      const run = await publish(view, ["a.zip"]);

      expect(run.status).toBe(1);
      expect(run.calls).toEqual([]);
    }
  });
});

describe("runCli", () => {
  it("creates a visualization app from the CLI in the repo root", async () => {
    const repoRoot = makeRepoRoot();
    process.chdir(repoRoot);

    const originalLog = console.log;
    const logs: string[] = [];
    console.log = (message?: unknown) => {
      logs.push(String(message));
    };

    try {
      await runCli([
        "code39-visualizer",
        "--template",
        "visualization",
        "--description",
        "Interactive Code 39 barcode visualizer",
        "--pages-slug",
        "code39",
        "--package-deps",
        "code39,draw-instructions-svg",
      ]);
    } finally {
      console.log = originalLog;
    }

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-visualizer");
    expect(fs.existsSync(path.join(appRoot, "package.json"))).toBe(true);
    expect(logs).toHaveLength(2);
    expect(logs[0]).toContain("Created visualization app at ");
    expect(logs[0]).toContain("code/programs/typescript/code39-visualizer");
    expect(logs[1]).toContain("npm install --package-lock-only --ignore-scripts");
    expect(logs[1]).toContain("commit package-lock.json");
  });

  it("requires renderer-app for electron wrappers", async () => {
    const repoRoot = makeRepoRoot();
    process.chdir(repoRoot);

    await expect(runCli(["code39-desktop", "--template", "electron-wrapper"])).rejects.toThrowError(
      "--renderer-app is required for --template electron-wrapper",
    );
  });

  it("creates an electron wrapper from the CLI", async () => {
    const repoRoot = makeRepoRoot();
    process.chdir(repoRoot);

    const originalLog = console.log;
    const logs: string[] = [];
    console.log = (message?: unknown) => {
      logs.push(String(message));
    };

    try {
      await runCli([
        "code39-desktop",
        "--template",
        "electron-wrapper",
        "--renderer-app",
        "code39-visualizer",
        "--renderer-package-deps",
        "code39,draw-instructions-svg",
        "--product-name",
        "Code 39 Desktop",
        "--app-id",
        "com.codingadventures.code39desktop",
        "--tag-prefix",
        "code39-desktop",
      ]);
    } finally {
      console.log = originalLog;
    }

    const appRoot = path.join(repoRoot, "code", "programs", "typescript", "code39-desktop");
    expect(fs.existsSync(path.join(appRoot, "electron", "main.ts"))).toBe(true);
    expect(logs).toHaveLength(1);
    expect(logs[0]).toContain("Created electron-wrapper app at ");
    expect(logs[0]).toContain("code/programs/typescript/code39-desktop");
  });
});

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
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
    expect(build).toContain("cd ../../../packages/typescript/code39 && npm install");
    expect(viteConfig).toContain('base: "/coding-adventures/code39/"');
    expect(workflow).toContain("DESTINATION_DIR: code39");
    expect(workflow).not.toContain("peaceiris");
    // Only the publishing job can write, and it neither checks out nor builds.
    const [buildJob, deployJob] = workflow.split("\n  deploy:\n");
    expect(workflow).toContain("permissions:\n  contents: read\n");
    expect(buildJob).not.toContain("contents: write");
    expect(buildJob).toContain("persist-credentials: false");
    expect(deployJob).toContain("contents: write");
    expect(deployJob).not.toContain("actions/checkout");
    expect(deployJob).not.toContain("npm ");
    expect(workflow).toContain('code/programs/typescript/code39-visualizer/**');
    expect(workflow).toContain('code/packages/typescript/lattice-transpiler/**');
    expect(workflow).toContain('uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1');
    expect(workflow).toContain('uses: actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1 # v7.1.0');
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

    for (const [file, install] of [["deploy-a.yml", "npm install"], ["release-a-desktop.yml", "npm ci"]] as const) {
      const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", file), "utf8");
      expect(workflow).toContain(`(cd code/packages/typescript/vite-plugin-lattice && ${install}`);
      // A bare `cd` would leave the shell inside the first package.
      expect(/^ {10}cd code\/packages\//m.test(workflow)).toBe(false);
    }
  });

  it("has the deploy workflow check the built output before publishing it", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: [] });
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-a.yml"), "utf8");
    const build = workflow.indexOf("npm run build");
    const check = workflow.indexOf(
      "cd code/programs/typescript/a\n          node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist\n",
    );
    // The check runs in the read-only job, so a bad bundle is never uploaded.
    const upload = workflow.indexOf("uses: actions/upload-artifact@");
    const deploy = workflow.indexOf("\n  deploy:\n");
    expect(build > -1 && check > build && upload > check && deploy > upload).toBe(true);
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

  it("holds the shared gh-pages lane from build through publish", async () => {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: [] });
    const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-a.yml"), "utf8");

    // Workflow level, so the build is inside the lane too. A job-level group of
    // the same name would deadlock against it, so there must be only this one.
    expect(workflow).toContain(
      "\nconcurrency:\n  group: gh-pages-deployment\n  cancel-in-progress: false\n  queue: max\n",
    );
    expect(workflow.match(/^\s*concurrency:/gm)?.length).toBe(1);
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
    expect(workflow).toContain('uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7');
    expect(workflow).toContain('uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8');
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
    const uses = [...(await releaseWorkflow()).matchAll(/uses: (.+)/g)].map((match) => match[1]!);

    expect(uses.length).toBeGreaterThan(3);
    expect(uses.filter((use) => !/^\S+@[0-9a-f]{40} # v\d/.test(use))).toEqual([]);
  });

  it("installs from lock files and runs no install scripts", async () => {
    const lines = runScripts(await releaseWorkflow()).join("\n").split("\n");
    const installs = lines.filter((line) => /npm (install|i|ci)\b|npm rebuild/.test(line));

    // The Lattice chain, the app's package, the renderer and the wrapper.
    expect(installs.length).toBeGreaterThan(10);
    expect(installs.filter((line) => !line.includes("npm ci --ignore-scripts"))).toEqual([]);
  });

  it("tells the wrapper's owner to commit the lock files it installs from", async () => {
    const repoRoot = makeRepoRoot();
    await generateElectronWrapper({
      repoRoot,
      name: "code39-desktop",
      description: "x",
      rendererApp: "code39-visualizer",
      rendererPackageDeps: [],
    });
    const readme = fs.readFileSync(
      path.join(repoRoot, "code", "programs", "typescript", "code39-desktop", "README.md"),
      "utf8",
    );

    expect(readme).toContain("npm ci --ignore-scripts");
    expect(readme).toContain("npm install --package-lock-only --ignore-scripts");
    expect(readme).toContain("`../code39-visualizer`");
  });

  it("gives the write token only to the job that runs no dependency code", async () => {
    const workflow = await releaseWorkflow();
    const [build, release] = workflow.split("\n  release:\n");

    expect(build).toContain("permissions:\n  contents: read");
    expect(build!.includes("contents: write")).toBe(false);
    expect(workflow.match(/contents: write/g)?.length).toBe(1);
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
    expect(logs).toHaveLength(1);
    expect(logs[0]).toContain("Created visualization app at ");
    expect(logs[0]).toContain("code/programs/typescript/code39-visualizer");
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

/**
 * Run the generated Pages publishing script under bash against a bare
 * repository on disk.  `rival` is committed by the server's update hook, which
 * then refuses that one push: the branch moves between our commit and our push.
 */
async function pagesServer(rival?: string) {
  const repoRoot = makeRepoRoot();
  await generateVisualizationApp({
    repoRoot,
    name: "code39-visualizer",
    description: "x",
    pagesSlug: "code39",
    packageDeps: [],
  });
  const workflow = fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-code39.yml"), "utf8");
  const script = runScripts(workflow).at(-1)!;
  const server = path.join(repoRoot, "server");
  const bare = path.join(server, "o", "r.git");
  // An empty file isolates git from the runner's own configuration.  Git for
  // Windows cannot open os.devNull (\\.\nul), so a real file is used.
  const gitConfig = path.join(repoRoot, "gitconfig");
  fs.writeFileSync(gitConfig, "");
  const env = {
    PATH: process.env.PATH,
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: gitConfig,
  };
  const git = (...args: string[]): string => {
    const result = spawnSync("git", args, { encoding: "utf8", env });
    expect(result.stderr && result.status !== 0 ? result.stderr : "").toBe("");
    return result.stdout;
  };
  git("init", "--quiet", "--bare", bare);
  const hookPath = path.join(bare, "hooks", "update");
  const rivalHook =
    [
      "#!/usr/bin/env bash",
      "set -e",
      "[ -e rival-pushed ] && exit 0",
      "touch rival-pushed",
      'export GIT_INDEX_FILE="$PWD/rival-index" GIT_AUTHOR_NAME=r GIT_AUTHOR_EMAIL=r@x',
      "export GIT_COMMITTER_NAME=r GIT_COMMITTER_EMAIL=r@x",
      'git read-tree "$2"',
      "blob=$(echo rival | git hash-object -w --stdin)",
      `git update-index --add --cacheinfo "100644,$blob,${rival}"`,
      'git update-ref "$1" "$(git commit-tree -p "$2" -m rival "$(git write-tree)")"',
      "exit 1",
    ].join("\n");
  let runs = 0;
  return {
    // The hook is installed or removed, not chmod-ed: Git for Windows ignores
    // the executable bit and would run a "disabled" hook.
    hook: (on: boolean): void => {
      if (on) fs.writeFileSync(hookPath, rivalHook, { mode: 0o755 });
      else fs.rmSync(hookPath, { force: true });
    },
    publish: (files: Record<string, string>, links: Record<string, string> = {}, standIns = "") => {
      const work = path.join(repoRoot, `run-${(runs += 1)}`);
      fs.mkdirSync(path.join(work, "site"), { recursive: true });
      for (const [name, text] of Object.entries(files)) {
        fs.mkdirSync(path.dirname(path.join(work, "site", name)), { recursive: true });
        fs.writeFileSync(path.join(work, "site", name), text);
      }
      for (const [name, target] of Object.entries(links)) fs.symlinkSync(target, path.join(work, "site", name));
      // Run from a file, as Actions does.  Stand-ins are put on PATH inside
      // bash, because Git for Windows' bash.exe prepends its own directories to
      // the PATH it inherits.
      fs.writeFileSync(
        path.join(work, "publish.sh"),
        ['if [ -n "$STAND_INS" ]; then PATH="$(cd "$STAND_INS" && pwd):$PATH"; fi', script, ""].join("\n"),
      );
      return spawnSync("bash", ["publish.sh"], {
        cwd: work,
        encoding: "utf8",
        env: {
          ...env,
          STAND_INS: standIns,
          GH_TOKEN: "secret-token",
          DESTINATION_DIR: "code39",
          GITHUB_SERVER_URL: pathToFileURL(server).href,
          GITHUB_REPOSITORY: "o/r",
          GITHUB_ACTOR: "octo",
          GITHUB_SHA: "a".repeat(40),
        },
      });
    },
    files: (): string[] => git("-C", bare, "ls-tree", "-r", "--name-only", "gh-pages").trim().split("\n"),
    log: (): string => git("-C", bare, "log", "-1", "--format=%s|%an", "gh-pages").trim(),
  };
}

describe("generated Pages publishing script", () => {
  it("creates the branch, then keeps what is already there", async () => {
    const server = await pagesServer();

    expect(server.publish({ "old.js": "1" }).status).toBe(0);
    expect(server.publish({ "index.html": "2" }).status).toBe(0);

    expect(server.files()).toEqual([".nojekyll", "code39/index.html", "code39/old.js"]);
    expect(server.log()).toBe(`deploy: ${"a".repeat(40)}|octo`);
    expect(server.publish({ "index.html": "2" }).stdout).toContain("Nothing new to publish.");
  });

  it("retries on the new tip when another directory moved the branch", async () => {
    const server = await pagesServer("other/index.html");
    server.hook(false);
    expect(server.publish({ "old.js": "1" }).status).toBe(0);
    server.hook(true);

    expect(server.publish({ "index.html": "2" }).status).toBe(0);
    expect(server.files()).toEqual([".nojekyll", "code39/index.html", "code39/old.js", "other/index.html"]);
  });

  it("fails rather than overwrite a newer build of the same directory", async () => {
    const server = await pagesServer("code39/index.html");
    server.hook(false);
    expect(server.publish({ "old.js": "1" }).status).toBe(0);
    server.hook(true);

    const run = server.publish({ "index.html": "2" });

    expect(run.status).toBe(1);
    expect(run.stdout).toContain("another deploy changed code39/");
    expect(run.stdout + run.stderr).not.toContain("secret-token");
  });

  it("refuses a symbolic link and publishes nothing", async () => {
    const server = await pagesServer();

    const run = server.publish({ "index.html": "1" }, { leak: "/etc/hostname" });

    expect(run.status).toBe(1);
    expect(run.stdout).toContain("symbolic link");
  });

  it("removes nested .git directories and ignores no file", async () => {
    const server = await pagesServer();

    const run = server.publish({
      "sub/.git/HEAD": "ref: refs/heads/main",
      "sub/page.html": "1",
      ".gitignore": "*.map",
      "app.js.map": "{}",
    });

    expect(run.status).toBe(0);
    expect(server.files()).toEqual([
      ".nojekyll",
      "code39/.gitignore",
      "code39/app.js.map",
      "code39/sub/page.html",
    ]);
  });

  it("counts a push that landed despite an error as published", async () => {
    const server = await pagesServer();
    // A stand-in git: the push happens, then reports failure.
    const bin = makeRepoRoot();
    const real = spawnSync("bash", ["-c", "command -v git"], { encoding: "utf8" }).stdout.trim();
    fs.writeFileSync(
      path.join(bin, "git"),
      [
        "#!/usr/bin/env bash",
        `"${real}" "$@" || exit $?`,
        '[ "$1" != push ] || { : > "${0%/*}/push-failed"; exit 1; }',
      ].join("\n"),
      { mode: 0o755 },
    );

    const run = server.publish({ "index.html": "1" }, {}, bin);

    expect(fs.existsSync(path.join(bin, "push-failed"))).toBe(true);
    expect(run.status).toBe(0);
    expect(run.stdout).not.toContain("another deploy");
  });

  it("refuses an empty site", async () => {
    const server = await pagesServer();

    expect(server.publish({}).status).toBe(1);
  });
});

/** `uses:` values that are not an action pinned to a full commit SHA. */
function unpinnedUses(workflow: string): string[] {
  return [...workflow.matchAll(/^[ -]*uses: (.*)$/gm)]
    .map((match) => match[1]!)
    .filter((use) => !/^actions\/[a-z-]+@[0-9a-f]{40} # v\d+(\.\d+)*$/.test(use));
}

describe("generated Pages workflow guards", () => {
  async function pagesWorkflow(): Promise<string> {
    const repoRoot = makeRepoRoot();
    await generateVisualizationApp({ repoRoot, name: "a", description: "x", packageDeps: [] });
    return fs.readFileSync(path.join(repoRoot, ".github", "workflows", "deploy-a.yml"), "utf8");
  }

  it("pins every action to a commit SHA", async () => {
    for (const workflow of [await pagesWorkflow(), await releaseWorkflow()]) {
      expect([...workflow.matchAll(/uses: /g)].length).toBeGreaterThan(3);
      expect(unpinnedUses(workflow)).toEqual([]);
    }
    // Negative control: a tag, or a short SHA, is reported.
    expect(unpinnedUses("      - uses: actions/checkout@v7\n")).toEqual(["actions/checkout@v7"]);
    expect(unpinnedUses("        uses: actions/checkout@3d3c42e # v7\n").length).toBe(1);
  });

  it("publishes only from main, and limits both jobs", async () => {
    const [build, deploy] = (await pagesWorkflow()).split("\n  deploy:\n");

    expect(deploy).toContain("    if: github.ref == 'refs/heads/main'\n");
    expect(build).toContain("    timeout-minutes: 30\n");
    expect(deploy).toContain("    timeout-minutes: 10\n");
    // The shared lane is the workflow's, so it covers both jobs.
    expect(build).toContain("\n  queue: max\n");
  });

  it("refuses a re-run once main has moved, before anything else", async () => {
    const workflow = await pagesWorkflow();
    const deploy = workflow.split("\n  deploy:\n")[1]!;
    const step = deploy.split("    steps:\n")[1]!.split("\n      - name: Download site")[0]!;
    expect(step).toContain("- name: Refuse a stale re-run\n        if: github.run_attempt != '1'\n");

    // Run the step against a local repository standing in for the server.
    const root = makeRepoRoot();
    const bare = path.join(root, "r.git");
    const config = path.join(root, "gitconfig");
    fs.writeFileSync(config, "");
    const env = { PATH: process.env.PATH, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: config };
    const git = (...args: string[]): string =>
      spawnSync("git", args, { encoding: "utf8", env, input: "" }).stdout.trim();
    git("init", "--quiet", "--bare", bare);
    const tree = git("-C", bare, "mktree");
    const tip = git("-C", bare, "-c", "user.name=a", "-c", "user.email=a@x", "commit-tree", "-m", "m", tree);
    git("-C", bare, "update-ref", "refs/heads/main", tip);
    fs.writeFileSync(path.join(root, "step.sh"), runScripts(workflow).find((s) => s.includes("ls-remote \"$REMOTE_URL"))!);
    const run = (sha: string) =>
      spawnSync("bash", ["step.sh"], {
        cwd: root,
        encoding: "utf8",
        env: {
          ...env,
          GH_TOKEN: "secret-token",
          RUN_SHA: sha,
          REMOTE_URL: pathToFileURL(bare).href,
          SERVER_URL: "https://example.invalid",
        },
      });

    expect(run(tip).status).toBe(0);
    const stale = run("0".repeat(40));
    expect(stale.status).toBe(1);
    expect(stale.stdout).toContain(
      `This re-run would publish ${"0".repeat(40)}, but main has moved on to ${tip}. ` +
        "A re-run may only republish main's current commit. The next run from main publishes the current site: " +
        "dispatch the workflow from main where it allows that, or wait for the next push to main that touches its paths.",
    );
    expect(stale.stdout + stale.stderr).not.toContain("secret-token");
  });
});

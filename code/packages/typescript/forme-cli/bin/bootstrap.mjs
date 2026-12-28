#!/usr/bin/env node

import { readFile } from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const dependencyFields = [
  "dependencies",
  "devDependencies",
  "optionalDependencies",
  "peerDependencies",
];

export async function localInstallOrder(projectDirectory) {
  const ordered = [];
  const visited = new Set();
  const visiting = new Set();

  async function visit(packageDirectory) {
    const directory = path.resolve(packageDirectory);
    if (visited.has(directory)) return;
    if (visiting.has(directory)) {
      throw new Error(`Local package dependency cycle at ${directory}`);
    }

    visiting.add(directory);
    const manifest = JSON.parse(
      await readFile(path.join(directory, "package.json"), "utf8"),
    );
    const localDependencies = dependencyFields.flatMap((field) =>
      Object.entries(manifest[field] ?? {})
        .filter(([, version]) => typeof version === "string" && version.startsWith("file:"))
        .map(([name, version]) => ({
          name,
          directory: path.resolve(directory, version.slice("file:".length)),
        })),
    );

    localDependencies.sort((left, right) => left.name.localeCompare(right.name));
    for (const dependency of localDependencies) await visit(dependency.directory);

    visiting.delete(directory);
    visited.add(directory);
    ordered.push(directory);
  }

  await visit(projectDirectory);
  return ordered;
}

/**
 * Does this package only work once it has been built?
 *
 * Most local packages export their TypeScript sources directly (`main:
 * src/index.ts`), so a plain `npm install` is enough. Some export compiled
 * output for plain `import`, for example
 *
 *     "exports": { ".": { "development": "./src/index.ts", "import": "./dist/index.js" } }
 *
 * Node resolves the `import` condition, so the `dist/` file has to exist
 * before anything imports the package. The answer is yes when any export
 * target points into `./dist/` and the package has a build script to make it.
 *
 *     exports target         build script   built here?
 *     ./src/index.ts         any            no
 *     ./dist/index.js        yes            yes
 *     ./dist/index.js        no             no (nothing to run)
 */
export function exportsBuiltOutput(manifest) {
  if (typeof manifest?.scripts?.build !== "string") return false;
  const targets = [];
  const collect = (value) => {
    if (typeof value === "string") targets.push(value);
    else if (value !== null && typeof value === "object") for (const inner of Object.values(value)) collect(inner);
  };
  collect(manifest.exports);
  return targets.some((target) => target.startsWith("./dist/"));
}

export function runCommand(command, args, cwd) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd, stdio: "inherit" });
    child.once("error", reject);
    child.once("exit", (code, signal) => {
      if (code === 0) return resolve();
      reject(new Error(signal
        ? `${command} terminated by ${signal} in ${cwd}`
        : `${command} exited with status ${code} in ${cwd}`));
    });
  });
}

export function npmInvocationForPlatform(platform = process.platform, executable = process.execPath) {
  return platform === "win32"
    ? {
        command: executable,
        argsPrefix: [path.win32.join(
          path.win32.dirname(executable),
          "node_modules",
          "npm",
          "bin",
          "npm-cli.js",
        )],
      }
    : { command: "npm", argsPrefix: [] };
}

export async function bootstrap(projectDirectory, options = {}) {
  const npm = options.npmCommand === undefined
    ? npmInvocationForPlatform()
    : { command: options.npmCommand, argsPrefix: [] };
  const install = options.install ?? runCommand;
  const log = options.log ?? console.log;
  const frozen = options.frozen === true;
  const requiredBuildsOnly = options.requiredBuildsOnly === true;
  for (const directory of await localInstallOrder(projectDirectory)) {
    const manifest = JSON.parse(
      await readFile(path.join(directory, "package.json"), "utf8"),
    );
    log(`[bootstrap] ${manifest.name ?? directory}`);
    await install(
      npm.command,
      [...npm.argsPrefix, ...(frozen
        ? [
            "ci",
            "--silent",
            "--ignore-scripts",
            "--legacy-peer-deps",
            "--audit=false",
            "--fund=false",
          ]
        : ["install", "--silent", "--package-lock=false", "--legacy-peer-deps"])],
      directory,
    );
    // Which packages get built here:
    //
    //     mode                              builds
    //     development                       only what exportsBuiltOutput names
    //     --frozen                          every package, the project too
    //     --frozen --required-builds-only   only what exportsBuiltOutput names
    //
    // The last is for a deploy: locked and script-free, running no more build
    // code than is needed to import the graph. The project's own build is the
    // workflow's next step, not part of installing it.
    if ((frozen && !requiredBuildsOnly) || exportsBuiltOutput(manifest)) {
      await install(
        npm.command,
        [...npm.argsPrefix, "run", "build", "--if-present"],
        directory,
      );
    }
  }
}

const scriptPath = fileURLToPath(import.meta.url);
if (process.argv[1] && path.resolve(process.argv[1]) === scriptPath) {
  const args = process.argv.slice(2);
  const known = ["--frozen", "--required-builds-only"];
  const frozen = args.includes("--frozen");
  const requiredBuildsOnly = args.includes("--required-builds-only");
  const positional = args.filter((argument) => !known.includes(argument));
  if (
    positional.length > 1 ||
    positional.some((argument) => argument.startsWith("--")) ||
    (requiredBuildsOnly && !frozen)
  ) {
    console.error("usage: bootstrap.mjs [project-directory] [--frozen [--required-builds-only]]");
    process.exitCode = 2;
  } else {
    bootstrap(path.resolve(positional[0] ?? process.cwd()), { frozen, requiredBuildsOnly }).catch((error) => {
      console.error(error instanceof Error ? error.message : error);
      process.exitCode = 1;
    });
  }
}

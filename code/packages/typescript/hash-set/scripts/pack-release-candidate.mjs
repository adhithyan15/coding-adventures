/**
 * Stage the built HashSet as a separately installable release candidate.
 *
 * Source `npm ci` still needs the adjacent HashMap package. Copying that
 * manifest into a tarball would leak a `file:` runtime dependency. We copy
 * only the public fields and replace that one source-only link with the
 * compatible registry range. No registry write or `npm pack` is done here.
 */
import { copyFile, lstat, mkdir, mkdtemp, readFile, readdir, realpath, rm, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";

const PACKAGE_NAME = "@coding-adventures/hash-set";
const MAP_NAME = "@coding-adventures/hash-map";
const MAP_VERSION = "0.3.0";
const SOURCE_MAP_LINK = "file:../hash-map";
const LOCAL_LINK = /^(?:file|link|workspace):/i;

function requireCondition(condition, message) {
  if (!condition) throw new Error(message);
}

async function readManifest(path) {
  return JSON.parse(await readFile(path, "utf8"));
}

async function copyRegular(source, destination) {
  const status = await lstat(source);
  requireCondition(status.isFile(), `release input must be a regular file: ${source}`);
  await copyFile(source, destination);
}

async function copyRegularTree(source, destination) {
  const status = await lstat(source);
  requireCondition(status.isDirectory(), `release input must be a directory: ${source}`);
  await mkdir(destination);
  for (const name of await readdir(source)) {
    const child = join(source, name);
    const target = join(destination, name);
    const childStatus = await lstat(child);
    if (childStatus.isDirectory()) await copyRegularTree(child, target);
    else if (childStatus.isFile()) await copyFile(child, target);
    else throw new Error(`release input contains nonregular entry: ${child}`);
  }
}

/** Return a newly created staging directory. Never overwrite or publish. */
export async function stageReleaseCandidate({ sourceDir, outputDir }) {
  requireCondition(typeof sourceDir === "string" && typeof outputDir === "string", "sourceDir and outputDir are required");
  const source = await realpath(sourceDir);
  await mkdir(outputDir, { recursive: true });
  const output = await realpath(outputDir);
  const withinSource = relative(source, output);
  requireCondition(withinSource === ".." || withinSource.startsWith(`..${process.platform === "win32" ? "\\" : "/"}`) || isAbsolute(withinSource),
    "output directory must be outside the source package");

  const manifest = await readManifest(join(source, "package.json"));
  const mapManifest = await readManifest(join(dirname(source), "hash-map", "package.json"));
  requireCondition(manifest.name === PACKAGE_NAME && /^\d+\.\d+\.\d+$/.test(manifest.version), "unexpected HashSet name or version");
  requireCondition(mapManifest.name === MAP_NAME && mapManifest.version === MAP_VERSION, "HashMap source version is not 0.3.0");
  requireCondition(manifest.type === "module" && manifest.main === "dist/index.js" && manifest.types === "dist/index.d.ts",
    "unexpected HashSet entry points");
  requireCondition(Object.keys(manifest.exports ?? {}).length === 1 &&
    Object.keys(manifest.exports?.["."] ?? {}).length === 2 &&
    manifest.exports?.["."]?.import === "./dist/index.js" && manifest.exports?.["."]?.types === "./dist/index.d.ts",
    "unexpected HashSet exports");
  requireCondition(Object.keys(manifest.dependencies ?? {}).length === 1 && manifest.dependencies[MAP_NAME] === SOURCE_MAP_LINK,
    "source runtime dependency closure changed");
  for (const name of ["index.js", "index.d.ts"]) {
    const status = await lstat(join(source, "dist", name));
    requireCondition(status.isFile(), `built dist/${name} is required`);
  }

  const publicManifest = {
    name: manifest.name,
    version: manifest.version,
    description: manifest.description,
    type: manifest.type,
    main: manifest.main,
    types: manifest.types,
    exports: manifest.exports,
    files: ["dist", "README.md", "CHANGELOG.md"],
    license: manifest.license,
    author: manifest.author,
    dependencies: { [MAP_NAME]: `^${MAP_VERSION}` },
  };
  for (const section of ["dependencies", "optionalDependencies", "peerDependencies", "devDependencies"]) {
    for (const specifier of Object.values(publicManifest[section] ?? {})) {
      requireCondition(typeof specifier === "string" && !LOCAL_LINK.test(specifier),
        "release manifest contains a local dependency link");
    }
  }

  const stage = await mkdtemp(join(output, "hash-set-candidate-"));
  try {
    await copyRegularTree(join(source, "dist"), join(stage, "dist"));
    await copyRegular(join(source, "README.md"), join(stage, "README.md"));
    await copyRegular(join(source, "CHANGELOG.md"), join(stage, "CHANGELOG.md"));
    await writeFile(join(stage, "package.json"), `${JSON.stringify(publicManifest, null, 2)}\n`, { flag: "wx" });
    return stage;
  } catch (error) {
    await rm(stage, { recursive: true, force: true });
    throw error;
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.length !== 2 || args[0] !== "--output-dir") {
    console.error("usage: npm run pack:release-candidate -- --output-dir <directory>");
    process.exitCode = 2;
  } else {
    stageReleaseCandidate({ sourceDir: resolve(dirname(fileURLToPath(import.meta.url)), ".."), outputDir: resolve(args[1]) })
      .then(stage => console.log(stage))
      .catch(error => { console.error(error.message); process.exitCode = 1; });
  }
}

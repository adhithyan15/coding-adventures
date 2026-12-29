import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { rmSync } from "node:fs";
import { mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { stageReleaseCandidate } from "./pack-release-candidate.mjs";

// BUILD invokes this through npm so the same npm CLI works on Linux/Windows.
const npmCli = process.env.npm_execpath;
if (!npmCli) throw new Error("run this gate through npm run test:release-candidate");
const source = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const tsc = join(source, "node_modules", "typescript", "bin", "tsc");
const output = await mkdtemp(join(tmpdir(), "hash-set-release-gate-"));
process.on("exit", () => rmSync(output, { recursive: true, force: true }));

async function command(file, args, cwd, log) {
  return await new Promise((done, fail) => {
    const child = spawn(file, args, { cwd, env: process.env, stdio: ["ignore", "pipe", "pipe"] });
    let text = "";
    child.stdout.on("data", bytes => { text += bytes; });
    child.stderr.on("data", bytes => { text += bytes; });
    child.on("error", fail);
    child.on("close", async code => {
      try { await writeFile(join(output, log), text); done({ code, text }); }
      catch (error) { fail(error); }
    });
  });
}

async function pack(directory, label) {
  const result = await command(process.execPath,
    [npmCli, "pack", "--ignore-scripts", "--json", "--pack-destination", output, directory],
    source, `${label}-pack.log`);
  if (result.code !== 0) throw new Error(`${label} pack failed: ${result.text}`);
  const filename = JSON.parse(result.text)[0]?.filename;
  if (!filename) throw new Error(`${label} pack did not return a filename`);
  return join(output, filename);
}

const stage = await stageReleaseCandidate({ sourceDir: source, outputDir: output });
const setTar = await pack(stage, "set");
const mapTar = await pack(join(source, "..", "hash-map"), "map");
const setSHA = createHash("sha256").update(await readFile(setTar)).digest("hex");
const mapBytes = await readFile(mapTar);
const mapSHA = createHash("sha256").update(mapBytes).digest("hex");
if (mapSHA !== "657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467") {
  throw new Error(`unreviewed Map tarball SHA: ${mapSHA}`);
}

async function scenario(name, available) {
  const requests = [];
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
    requests.push(path);
    if (!available) {
      response.writeHead(404, { "content-type": "application/json" });
      response.end('{"error":"Map omitted by negative-control registry"}');
      return;
    }
    if (path === "/@coding-adventures/hash-map") {
      const tarball = `http://127.0.0.1:${server.address().port}/@coding-adventures/hash-map/-/hash-map-0.3.0.tgz`;
      const metadata = {
        name: "@coding-adventures/hash-map",
        "dist-tags": { latest: "0.3.0" },
        versions: { "0.3.0": {
          name: "@coding-adventures/hash-map", version: "0.3.0",
          dist: { tarball, shasum: createHash("sha1").update(mapBytes).digest("hex"),
            integrity: `sha512-${createHash("sha512").update(mapBytes).digest("base64")}` },
        } },
      };
      response.writeHead(200, { "content-type": "application/vnd.npm.install-v1+json" });
      response.end(JSON.stringify(metadata));
    } else if (path === "/@coding-adventures/hash-map/-/hash-map-0.3.0.tgz") {
      response.writeHead(200, { "content-type": "application/octet-stream", "content-length": mapBytes.length });
      response.end(mapBytes);
    } else {
      response.writeHead(404, { "content-type": "application/json" });
      response.end('{"error":"unexpected registry request"}');
    }
  });
  await new Promise((done, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", done); });
  try {
    const consumer = join(output, name);
    await mkdir(consumer);
    await writeFile(join(consumer, "package.json"), '{"private":true,"type":"module"}\n');
    const registry = `http://127.0.0.1:${server.address().port}`;
    const install = await command(process.execPath, [npmCli, "install", "--ignore-scripts", "--no-audit", "--no-fund", "--fetch-retries=0", `--cache=${join(consumer, "cache")}`, `--registry=${registry}`, setTar], consumer, `${name}-install.log`);
    await writeFile(join(output, `${name}-requests.json`), JSON.stringify(requests, null, 2) + "\n");
    return { consumer, install, requests };
  } finally {
    await new Promise(done => server.close(done));
  }
}

const positive = await scenario("positive", true);
if (positive.install.code !== 0) throw new Error(`positive install failed: ${positive.install.text}`);
const listing = await command(process.execPath, [npmCli, "ls", "--all"], positive.consumer, "positive-npm-ls.log");
if (listing.code !== 0) throw new Error(`positive npm dependency tree invalid: ${listing.text}`);
const consumerCode = `import { HashSet, OpenAddressingHashSet, SeparateChainingHashSet } from '@coding-adventures/hash-set';
const old = new HashSet<string>(['alpha']);
const next = old.add('beta');
if (old.has('beta') || !next.has('beta')) throw Error('immutable HashSet');
for (const Strategy of [OpenAddressingHashSet, SeparateChainingHashSet]) {
  const set = new Strategy<string>(key => key.length, (a, b) => a === b);
  set.add('a').add('bb');
  const before = [...set];
  set.delete('a'); set.add('ccc');
  if (set.size !== 2 || !set.has('ccc') || before.join(',') !== 'a,bb' || [...set].join(',') !== 'bb,ccc') throw Error('mutable HashSet');
}
console.log('strict NodeNext immutable and both mutable HashSet strategies passed');
`;
await writeFile(join(positive.consumer, "consumer.ts"), consumerCode);
await writeFile(join(positive.consumer, "tsconfig.json"), JSON.stringify({
  compilerOptions: { module: "NodeNext", moduleResolution: "NodeNext", target: "ES2022", strict: true,
    noUncheckedIndexedAccess: true, skipLibCheck: false, outDir: "dist" }, include: ["consumer.ts"],
}) + "\n");
const types = await command(process.execPath, [tsc, "-p", "tsconfig.json"], positive.consumer, "positive-tsc.log");
if (types.code !== 0) throw new Error(`strict consumer compile failed: ${types.text}`);
const runtime = await command(process.execPath, ["dist/consumer.js"], positive.consumer, "positive-runtime.log");
if (runtime.code !== 0) throw new Error(`consumer runtime failed: ${runtime.text}`);
const negative = await scenario("missing-map", false);
if (negative.install.code === 0) throw new Error("missing-Map negative control unexpectedly installed");
if (!negative.requests.includes("/@coding-adventures/hash-map")) throw new Error("negative control did not request HashMap");
console.log(JSON.stringify({ mapSHA, setSHA, positiveRequests: positive.requests, npmLs: listing.text.trim(),
  runtime: runtime.text.trim(), missingMapInstallExit: negative.install.code, negativeRequests: negative.requests }, null, 2));

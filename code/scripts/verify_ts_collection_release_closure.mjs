/** Local, artifact-level gate for the six TypeScript collection candidates. */
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { join, resolve } from "node:path";
import { gunzipSync } from "node:zlib";

function options(args) {
  const result = {};
  for (let i = 0; i < args.length; i += 2) {
    assert.match(args[i] ?? "", /^--(record|artifacts|repo|output|npm-cli|tsc)$/);
    assert.ok(args[i + 1], `missing value for ${args[i]}`);
    result[args[i].slice(2)] = resolve(args[i + 1]);
  }
  for (const key of ["record", "artifacts", "repo", "output", "npm-cli", "tsc"]) {
    assert.ok(result[key], `--${key} is required`);
  }
  return result;
}

function sha256(bytes) { return createHash("sha256").update(bytes).digest("hex"); }

/** Read regular members of npm's deterministic tarball without a host tar CLI. */
function members(tgz) {
  const tar = gunzipSync(tgz);
  const files = new Map();
  for (let offset = 0; offset + 512 <= tar.length;) {
    const header = tar.subarray(offset, offset + 512);
    if (header.every(byte => byte === 0)) break;
    const field = (start, end) => header.subarray(start, end).toString("utf8").split("\0")[0];
    const prefix = field(345, 500);
    const path = [prefix, field(0, 100)].filter(Boolean).join("/");
    const size = Number.parseInt(field(124, 136).trim(), 8);
    const kind = header[156];
    assert.ok(path.startsWith("package/") && !path.split("/").includes(".."), `unsafe tar member ${path}`);
    assert.ok(Number.isSafeInteger(size) && size >= 0, `bad tar size ${path}`);
    assert.ok(kind === 0 || kind === 48 || kind === 53, `nonregular tar member ${path}`);
    if (kind !== 53) {
      assert.ok(!files.has(path), `duplicate tar member ${path}`);
      files.set(path, tar.subarray(offset + 512, offset + 512 + size));
    }
    offset += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

async function run(file, args, cwd, logPath) {
  const result = await new Promise((done, fail) => {
    const child = spawn(file, args, { cwd, env: { ...process.env, npm_config_update_notifier: "false" }, stdio: ["ignore", "pipe", "pipe"] });
    let output = "";
    child.stdout.on("data", part => { output += part; });
    child.stderr.on("data", part => { output += part; });
    child.on("error", fail);
    child.on("close", code => done({ code, output }));
  });
  await writeFile(logPath, result.output);
  return result;
}

const smoke = {
  "dynamic-array": `import { DynamicArray } from '@coding-adventures/dynamic-array';
const x = new DynamicArray<number>(); x.append(7); x.append(9);
if (x.get(0) !== 7 || x.pop() !== 9) throw Error('dynamic-array');`,
  "linked-list": `import { SinglyLinkedList, DoublyLinkedList } from '@coding-adventures/linked-list';
for (const List of [SinglyLinkedList, DoublyLinkedList]) {
  const x = new List<number>(); x.append(7); x.prepend(5);
  if (x.popFront() !== 5 || x.popBack() !== 7) throw Error('linked-list');
}`,
  "ring-buffer-deque": `import { RingBufferDeque } from '@coding-adventures/ring-buffer-deque';
const x = new RingBufferDeque<number>(); x.pushBack(7); x.pushFront(5);
if (x.popFront() !== 5 || x.popBack() !== 7) throw Error('ring-buffer-deque');`,
  "stack-queue": `import { Stack, Queue } from '@coding-adventures/stack-queue';
const s = new Stack<number>(); const q = new Queue<number>();
s.push(7); s.push(9); q.enqueue(7); q.enqueue(9);
if (s.pop() !== 9 || q.dequeue() !== 7) throw Error('stack-queue');`,
  "hash-map": `import { HashMap, OpenAddressingHashTable, SeparateChainingHashTable } from '@coding-adventures/hash-map';
if (new HashMap<string, number>().set('a', 7).get('a') !== 7) throw Error('hash-map');
for (const Table of [OpenAddressingHashTable, SeparateChainingHashTable]) {
  const t = new Table<string, number>(s => s.length, (a,b) => a === b);
  t.set('a', 7); if (t.get('a') !== 7) throw Error('hash-table');
}`,
  "hash-set": `import { HashSet, OpenAddressingHashSet, SeparateChainingHashSet } from '@coding-adventures/hash-set';
const old = new HashSet<string>(['a']); const next = old.add('bb');
if (old.has('bb') || !next.has('bb')) throw Error('immutable hash-set');
for (const SetType of [OpenAddressingHashSet, SeparateChainingHashSet]) {
  const s = new SetType<string>(key => key.length, (a,b) => a === b);
  s.add('a').add('bb'); if (s.size !== 2 || !s.has('bb')) throw Error('mutable hash-set');
}`,
};

const flags = options(process.argv.slice(2));
const record = JSON.parse(await readFile(flags.record, "utf8"));
assert.equal(record.schema_version, 1);
assert.equal(record.status, "local-candidate-only");
assert.equal(record.packages.length, 6);
const ids = record.packages.map(item => item.id);
assert.deepEqual(ids, ["dynamic-array", "linked-list", "ring-buffer-deque", "stack-queue", "hash-map", "hash-set"]);
assert.ok(ids.indexOf("hash-map") < ids.indexOf("hash-set"));
await mkdir(flags.output);
const artifacts = new Map();
for (const item of record.packages) {
  assert.equal(item.name, `@coding-adventures/${item.id}`);
  assert.match(item.source_ref, /^[a-f0-9]{40}$/);
  const tree = execFileSync("git", ["-C", flags.repo, "rev-parse", `${item.source_ref}:code/packages/typescript/${item.id}`], { encoding: "utf8" }).trim();
  assert.equal(tree, item.source_tree, `source tree ${item.id}`);
  for (const dependency of item.release_after) assert.ok(ids.indexOf(dependency) < ids.indexOf(item.id), `release order ${item.id}`);
  assert.equal(item.tarball, `coding-adventures-${item.id}-${item.version}.tgz`);
  const bytes = await readFile(join(flags.artifacts, item.tarball));
  assert.equal(sha256(bytes), item.sha256, `tarball checksum ${item.id}`);
  const files = members(bytes);
  const manifest = JSON.parse(files.get("package/package.json")?.toString("utf8") ?? "null");
  assert.equal(manifest.name, item.name);
  assert.equal(manifest.version, item.version);
  assert.equal(manifest.type, "module");
  assert.deepEqual(manifest.exports?.["."], item.exports);
  for (const entry of Object.values(item.exports)) assert.ok(files.has(`package/${entry.slice(2)}`), `missing export ${item.id}:${entry}`);
  assert.deepEqual(manifest.dependencies ?? {}, item.runtime_dependencies);
  for (const value of Object.values(manifest.dependencies ?? {})) assert.doesNotMatch(value, /^(?:file|link|workspace):/i);
  artifacts.set(item.id, { item, bytes });
}
assert.deepEqual(record.packages.at(-1).release_after, ["hash-map"]);
assert.deepEqual(record.packages.at(-1).runtime_dependencies, { "@coding-adventures/hash-map": "^0.3.0" });
assert.equal(record.packages.at(-2).version, "0.3.0");

/** Every scenario gets its own cache and loopback registry. */
async function installScenario(item, mode) {
  const mapBytes = artifacts.get("hash-map").bytes;
  const requests = [];
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
    requests.push(path);
    const mapPath = "/@coding-adventures/hash-map";
    if (mode === "missing" || (path !== mapPath && path !== `${mapPath}/-/hash-map-0.3.0.tgz`)) {
      response.writeHead(404, { "content-type": "application/json" });
      response.end('{"error":"artifact unavailable in local registry"}');
      return;
    }
    if (path === mapPath) {
      const offered = mode === "wrong" ? "0.4.0" : "0.3.0";
      const tarball = `http://127.0.0.1:${server.address().port}${mapPath}/-/hash-map-0.3.0.tgz`;
      const metadata = { name: "@coding-adventures/hash-map", "dist-tags": { latest: offered },
        versions: { [offered]: { name: "@coding-adventures/hash-map", version: offered,
          dist: { tarball, shasum: createHash("sha1").update(mapBytes).digest("hex"),
            integrity: `sha512-${createHash("sha512").update(mapBytes).digest("base64")}` } } } };
      response.writeHead(200, { "content-type": "application/vnd.npm.install-v1+json" });
      response.end(JSON.stringify(metadata));
    } else {
      response.writeHead(200, { "content-type": "application/octet-stream", "content-length": mapBytes.length });
      response.end(mapBytes);
    }
  });
  await new Promise((done, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", done); });
  const name = mode === "exact" ? item.id : `${item.id}-${mode}`;
  const consumer = join(flags.output, name);
  try {
    await mkdir(consumer);
    await writeFile(join(consumer, "package.json"), '{"private":true,"type":"module"}\n');
    const registry = `http://127.0.0.1:${server.address().port}`;
    const args = [flags["npm-cli"], "install", "--ignore-scripts", "--no-audit", "--no-fund",
      "--fetch-retries=0", `--cache=${join(consumer, "cache")}`, `--registry=${registry}`];
    if (item.id !== "hash-set") args.push("--offline");
    args.push(join(flags.artifacts, item.tarball));
    const installed = await run(process.execPath, args, consumer, join(flags.output, `${name}-install.log`));
    await writeFile(join(flags.output, `${name}-requests.json`), JSON.stringify(requests, null, 2) + "\n");
    return { consumer, installed, requests };
  } finally {
    await new Promise(done => server.close(done));
  }
}

const results = [];
for (const item of record.packages) {
  const result = await installScenario(item, "exact");
  assert.equal(result.installed.code, 0, `${item.id} install: ${result.installed.output}`);
  const tree = await run(process.execPath, [flags["npm-cli"], "ls", "--all"], result.consumer,
    join(flags.output, `${item.id}-npm-ls.log`));
  assert.equal(tree.code, 0, `${item.id} npm ls: ${tree.output}`);
  if (item.id === "hash-set") {
    assert.ok(result.requests.includes("/@coding-adventures/hash-map"), "HashSet did not resolve Map metadata");
    assert.ok(result.requests.includes("/@coding-adventures/hash-map/-/hash-map-0.3.0.tgz"), "HashSet did not fetch pinned Map tarball");
    assert.match(tree.output, /@coding-adventures\/hash-map@0\.3\.0/);
  } else {
    assert.ok(!result.requests.includes("/@coding-adventures/hash-map"), `unexpected Map registry request from ${item.id}`);
  }
  await writeFile(join(result.consumer, "consumer.ts"), smoke[item.id] + `\nconsole.log('${item.id} strict packed consumer passed');\n`);
  await writeFile(join(result.consumer, "tsconfig.json"), JSON.stringify({
    compilerOptions: { module: "NodeNext", moduleResolution: "NodeNext", target: "ES2022", strict: true,
      noUncheckedIndexedAccess: true, skipLibCheck: false, outDir: "dist" }, include: ["consumer.ts"],
  }) + "\n");
  const checked = await run(process.execPath, [flags.tsc, "-p", "tsconfig.json"], result.consumer,
    join(flags.output, `${item.id}-tsc.log`));
  assert.equal(checked.code, 0, `${item.id} strict TypeScript: ${checked.output}`);
  const executed = await run(process.execPath, ["dist/consumer.js"], result.consumer,
    join(flags.output, `${item.id}-runtime.log`));
  assert.equal(executed.code, 0, `${item.id} runtime: ${executed.output}`);
  results.push({ id: item.id, sha256: item.sha256, npm_ls_exit: tree.code,
    typescript_exit: checked.code, runtime_exit: executed.code,
    registry_requests: result.requests.filter(path => path.startsWith("/@coding-adventures/")) });
}

const set = record.packages.at(-1);
const controls = {};
for (const mode of ["missing", "wrong"]) {
  const result = await installScenario(set, mode);
  assert.notEqual(result.installed.code, 0, `${mode} Map control unexpectedly installed`);
  assert.ok(result.requests.includes("/@coding-adventures/hash-map"), `${mode} control did not request Map`);
  controls[mode] = { install_exit: result.installed.code,
    registry_requests: result.requests.filter(path => path.startsWith("/@coding-adventures/")) };
}
const summary = { schema_version: 1, status: "local-candidate-only", base_main: record.base_main,
  release_order: ids, artifacts: results, negative_controls: controls };
await writeFile(join(flags.output, "summary.json"), JSON.stringify(summary, null, 2) + "\n");
console.log(JSON.stringify(summary, null, 2));

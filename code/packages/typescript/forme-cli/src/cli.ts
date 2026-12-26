import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { constants, type BigIntStats } from "node:fs";
import { access, lstat, mkdir, open, rm, writeFile } from "node:fs/promises";
import { dirname, extname, isAbsolute, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import {
  ParseErrors,
  Parser,
  SpecError,
  type ParseResult,
} from "@coding-adventures/cli-builder";
import {
  snapshotFromOutputs,
  startDevServer,
  type DevServer,
} from "@coding-adventures/forme-dev-server";
import {
  type Orchestrator,
  type Pipeline,
  type RunResult,
} from "@coding-adventures/forme-orchestrator";
import {
  ConfigError,
  isStageRef,
  loadTsConfig,
  MAX_TOML_CONFIG_BYTES,
  parseTomlConfig,
  type PipelineConfig,
} from "@coding-adventures/forme-pipeline-config";
import { type CancellationToken } from "@coding-adventures/forme-stage";
import { createWindowsInstallAclVerifier } from "@coding-adventures/forme-sandbox-windows";
import { watchProject } from "./project-watcher.js";
import { processHostPorts } from "./host-ports.js";
import { executeDeploy, materializeDeployInput, type DeployInvocation } from "./deploy.js";
import {
  executePluginInstall,
  type CapabilityReview,
  type PluginInstallInvocation,
  type ProductPluginInstallResult,
} from "./install.js";
import { createProductOrchestrator } from "./runtime.js";

export const EXIT_OK = 0;
export const EXIT_BUILD_FAILED = 1;
export const EXIT_USAGE_OR_CONFIG = 2;
export const EXIT_CANCELLED = 130;

const execFileAsync = promisify(execFile);
const WINDOWS_CONFIG_READ_TIMEOUT_MS = 5_000;
const WINDOWS_BOUNDED_READ_SCRIPT = String.raw`
const fs = require("node:fs");
const path = process.argv[1];
const maximum = Number(process.argv[2]);
const sameFile = (left, right) => left.dev === right.dev && left.ino === right.ino;
const sameSnapshot = (left, right) => sameFile(left, right) &&
  left.nlink === right.nlink && left.size === right.size &&
  left.mtimeNs === right.mtimeNs && left.ctimeNs === right.ctimeNs;
const safe = metadata => metadata.isFile() && !metadata.isSymbolicLink() && metadata.nlink === 1n;
const before = fs.lstatSync(path, { bigint: true });
if (!safe(before)) throw new Error("TOML config must be one unlinked regular file");
let descriptor;
try {
  descriptor = fs.openSync(path, fs.constants.O_RDONLY);
  const opened = fs.fstatSync(descriptor, { bigint: true });
  if (!safe(opened) || !sameFile(before, opened)) throw new Error("TOML config changed while opening");
  if (opened.size > BigInt(maximum)) throw new Error("TOML config exceeds its byte limit");
  const buffer = Buffer.alloc(maximum + 1);
  let offset = 0;
  while (offset < buffer.length) {
    const count = fs.readSync(descriptor, buffer, offset, buffer.length - offset, offset);
    if (count === 0) break;
    offset += count;
  }
  if (offset > maximum) throw new Error("TOML config exceeds its byte limit");
  const afterHandle = fs.fstatSync(descriptor, { bigint: true });
  const afterPath = fs.lstatSync(path, { bigint: true });
  if (!safe(afterHandle) || !safe(afterPath) ||
      !sameSnapshot(opened, afterHandle) || !sameFile(afterHandle, afterPath)) {
    throw new Error("TOML config changed while reading");
  }
  process.stdout.write(buffer.subarray(0, offset).toString("base64"));
} finally {
  if (descriptor !== undefined) fs.closeSync(descriptor);
}
`;

const DEFAULT_CONFIG_NAMES = [
  "forme.config.ts",
  "forme.config.mts",
  "forme.config.js",
  "forme.config.mjs",
  "forme.config.toml",
] as const;

const CLI_SPEC_PATH = fileURLToPath(new URL("../forme.cli.json", import.meta.url));
const verifyWindowsAcl = createWindowsInstallAclVerifier();

export interface CliIO {
  readonly stdout: { write(value: string): unknown };
  readonly stderr: { write(value: string): unknown };
  cwd(): string;
  chdir(path: string): void;
  access(path: string): Promise<void>;
  remove(path: string): Promise<void>;
  writeFile(path: string, value: string): Promise<void>;
}

export interface CliServices {
  loadConfig(path: string): Promise<PipelineConfig>;
  createOrchestrator(
    cacheRoot: string | null,
    runtime: {
      readonly config: PipelineConfig;
      readonly projectRoot: string;
      readonly signal?: AbortSignal;
    },
  ): Orchestrator | Promise<Orchestrator>;
  startDevServer(options: { readonly port: number }): Promise<DevServer>;
  watchProject(root: string, ignoredPaths: readonly string[]): AsyncIterable<unknown>;
  installPlugin(invocation: PluginInstallInvocation): Promise<ProductPluginInstallResult>;
}

export interface RunCliOptions {
  readonly cancellation?: CancellationToken;
  readonly reviewCapability?: (review: CapabilityReview) => Promise<boolean>;
}

interface ParsedArgs {
  readonly command: "build" | "check" | "clean" | "watch";
  readonly configPath: string | null;
  readonly reproducible: boolean;
  readonly reportPath: string | null;
  readonly port: number;
  readonly debounceMs: number;
  readonly deployInput: string | null;
}

const defaultIO: CliIO = {
  stdout: process.stdout,
  stderr: process.stderr,
  cwd: () => process.cwd(),
  chdir: path => process.chdir(path),
  access,
  remove: path => rm(path, { recursive: true, force: true }),
  writeFile: async (path, value) => {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, value, "utf8");
  },
};

const defaultServices: CliServices = {
  loadConfig: loadProjectConfig,
  createOrchestrator: (cacheRoot, runtime) => createProductOrchestrator({
    ...runtime,
    cacheRoot,
  }),
  startDevServer: options => startDevServer(options),
  watchProject: (root, ignoredPaths) => watchProject(root, ignoredPaths),
  installPlugin: invocation => executePluginInstall({
    ...invocation,
    ...(process.platform === "win32" ? { verifyWindowsAcl } : {}),
  }),
};

/** Dispatch executable configs and declarative data without guessing formats. */
async function loadProjectConfig(path: string): Promise<PipelineConfig> {
  const extension = extname(path).toLowerCase();
  if (extension === ".toml") return parseTomlConfig(await readBoundedToml(path));
  if ([".ts", ".mts", ".js", ".mjs"].includes(extension)) return loadTsConfig(path);
  throw new Error(`unsupported Forme config extension ${JSON.stringify(extension || "<none>")}`);
}

/**
 * Read at most the parser's advertised source ceiling plus one sentinel byte.
 * The second size check closes the stat/read race if a file grows after stat.
 */
async function readBoundedToml(path: string): Promise<string> {
  if (process.platform === "win32") return readBoundedTomlOnWindows(path);

  const before = await lstat(path, { bigint: true });
  requireSafeConfigFile(before, path);
  const flags = constants.O_RDONLY | constants.O_NONBLOCK | constants.O_NOFOLLOW;
  const handle = await open(path, flags);
  try {
    const opened = await handle.stat({ bigint: true });
    requireSafeConfigFile(opened, path);
    if (!sameFile(before, opened)) throw new Error(`TOML config identity changed while opening: ${path}`);
    if (opened.size > BigInt(MAX_TOML_CONFIG_BYTES)) {
      throw new Error(`TOML config exceeds ${MAX_TOML_CONFIG_BYTES}-byte limit: ${path}`);
    }
    const buffer = Buffer.alloc(MAX_TOML_CONFIG_BYTES + 1);
    let offset = 0;
    while (offset < buffer.byteLength) {
      const { bytesRead } = await handle.read(buffer, offset, buffer.byteLength - offset, offset);
      if (bytesRead === 0) break;
      offset += bytesRead;
    }
    if (offset > MAX_TOML_CONFIG_BYTES) {
      throw new Error(`TOML config exceeds ${MAX_TOML_CONFIG_BYTES}-byte limit: ${path}`);
    }
    const [afterHandle, afterPath] = await Promise.all([
      handle.stat({ bigint: true }),
      lstat(path, { bigint: true }),
    ]);
    requireSafeConfigFile(afterHandle, path);
    requireSafeConfigFile(afterPath, path);
    if (!sameSnapshot(opened, afterHandle) || !sameFile(afterHandle, afterPath)) {
      throw new Error(`TOML config identity or contents changed while reading: ${path}`);
    }
    return new TextDecoder("utf-8", { fatal: true }).decode(buffer.subarray(0, offset));
  } finally {
    await handle.close();
  }
}

async function readBoundedTomlOnWindows(path: string): Promise<string> {
  const maxBuffer = Math.ceil((MAX_TOML_CONFIG_BYTES + 1) * 4 / 3) + 1024;
  const { stdout } = await execFileAsync(
    process.execPath,
    ["--eval", WINDOWS_BOUNDED_READ_SCRIPT, path, String(MAX_TOML_CONFIG_BYTES)],
    {
      encoding: "utf8",
      maxBuffer,
      timeout: WINDOWS_CONFIG_READ_TIMEOUT_MS,
      killSignal: "SIGKILL",
      windowsHide: true,
    },
  );
  const bytes = Buffer.from(stdout, "base64");
  if (bytes.byteLength > MAX_TOML_CONFIG_BYTES) {
    throw new Error(`TOML config exceeds ${MAX_TOML_CONFIG_BYTES}-byte limit: ${path}`);
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

function requireSafeConfigFile(metadata: BigIntStats, path: string): void {
  if (metadata.isSymbolicLink()) throw new Error(`TOML config must not be a symbolic link: ${path}`);
  if (!metadata.isFile()) throw new Error(`TOML config is not a regular file: ${path}`);
  if (metadata.nlink !== 1n) throw new Error(`TOML config must not have multiple hard links: ${path}`);
}

function sameFile(left: BigIntStats, right: BigIntStats): boolean {
  return left.dev === right.dev && left.ino === right.ino;
}

function sameSnapshot(left: BigIntStats, right: BigIntStats): boolean {
  return sameFile(left, right) && left.nlink === right.nlink && left.size === right.size &&
    left.mtimeNs === right.mtimeNs && left.ctimeNs === right.ctimeNs;
}

export async function run(
  argv: readonly string[],
  io: CliIO = defaultIO,
  options: RunCliOptions = {},
  services: CliServices = defaultServices,
): Promise<number> {
  let parsed: ReturnType<Parser["parse"]>;
  try {
    const effectiveArgv = argv.length === 0 ? ["--help"] : [...argv];
    parsed = new Parser(CLI_SPEC_PATH, ["forme", ...effectiveArgv]).parse();
  } catch (error) {
    if (error instanceof ParseErrors) {
      for (const entry of error.errors) diagnostic(io, "E_USAGE", entry.message);
    } else if (error instanceof SpecError) {
      diagnostic(io, "E_CLI_SPEC", error.message);
    } else {
      diagnostic(io, "E_CLI_SPEC", message(error));
    }
    return EXIT_USAGE_OR_CONFIG;
  }

  if ("text" in parsed) {
    io.stdout.write(`${parsed.text}\n`);
    return EXIT_OK;
  }
  if ("version" in parsed) {
    io.stdout.write(`${parsed.version}\n`);
    return EXIT_OK;
  }

  if (parsed.commandPath[1] === "deploy") {
    const originalCwd = io.cwd();
    try {
      const args = deployInvocation(parsed, originalCwd, options.cancellation);
      if (args.dryRun && typeof parsed.flags["report"] === "string") {
        throw new Error("--dry-run cannot be combined with --report because dry-run performs zero writes");
      }
      const report = await executeDeploy(args, processHostPorts);
      const reportPath = parsed.flags["report"];
      if (typeof reportPath === "string") {
        await io.writeFile(isAbsolute(reportPath) ? reportPath : resolve(originalCwd, reportPath), report);
      } else {
        io.stdout.write(report);
      }
      return EXIT_OK;
    } catch (error) {
      if (options.cancellation?.cancelled === true) {
        diagnostic(io, "E_CANCELLED", options.cancellation.reason ?? "deployment cancelled");
        return EXIT_CANCELLED;
      }
      diagnostic(io, "E_DEPLOY", message(error));
      return EXIT_USAGE_OR_CONFIG;
    }
  }

  if (parsed.commandPath[1] === "install") {
    const originalCwd = io.cwd();
    try {
      const packageArgument = parsed.arguments["package"];
      if (typeof packageArgument !== "string") throw new Error("a local plugin package directory is required");
      const configFlag = parsed.flags["config"];
      const configPath = await resolveConfigPath(
        typeof configFlag === "string" ? configFlag : null,
        originalCwd,
        io,
      );
      const projectRoot = dirname(configPath);
      io.chdir(projectRoot);
      const config = await services.loadConfig(configPath);
      const result = await services.installPlugin({
        packagePath: isAbsolute(packageArgument) ? packageArgument : resolve(originalCwd, packageArgument),
        projectRoot,
        storageRoot: resolve(projectRoot, config.settings.storageRoot),
        cacheDir: config.settings.cacheDir === null ? null : resolve(projectRoot, config.settings.cacheDir),
        cancellation: options.cancellation,
        reviewCapability: options.reviewCapability,
      });
      io.stdout.write(
        `forme install: ${safeAscii(result.pluginName)}@${safeAscii(result.pluginVersion)} ${safeAscii(result.status)} (${safeAscii(result.trustTier)}; ${result.grantedCapabilities.length} grant${result.grantedCapabilities.length === 1 ? "" : "s"})\n`,
      );
      return EXIT_OK;
    } catch (error) {
      if (options.cancellation?.cancelled === true) {
        diagnostic(io, "E_CANCELLED", options.cancellation.reason ?? "plugin installation cancelled");
        return EXIT_CANCELLED;
      }
      diagnostic(io, "E_INSTALL", message(error));
      return EXIT_USAGE_OR_CONFIG;
    } finally {
      io.chdir(originalCwd);
    }
  }

  let args: ParsedArgs;
  try {
    args = invocation(parsed);
  } catch (error) {
    diagnostic(io, "E_USAGE", message(error));
    return EXIT_USAGE_OR_CONFIG;
  }

  const originalCwd = io.cwd();
  let orchestrator: Orchestrator | null = null;
  try {
    const configPath = await resolveConfigPath(args.configPath, originalCwd, io);
    const projectRoot = dirname(configPath);
    io.chdir(projectRoot);
    let config = await services.loadConfig(configPath);
    if (args.reproducible) {
      config = {
        ...config,
        settings: { ...config.settings, reproducibleBuild: true },
      };
    }

    orchestrator = await services.createOrchestrator(
      projectCacheRoot(config, projectRoot),
      {
        config,
        projectRoot,
        ...(options.cancellation === undefined ? {} : { signal: options.cancellation.signal }),
      },
    );
    const pipeline = await orchestrator.buildPipeline(config);

    if (args.command === "watch") {
      return await runWatch(
        config,
        pipeline,
        orchestrator,
        projectRoot,
        args,
        io,
        options,
        services,
      );
    }

    if (args.command === "check") {
      const count = pipeline.dag.topoOrder.length;
      io.stdout.write(
        `forme check: ${safeAscii(config.name)} is valid (${count} stage${count === 1 ? "" : "s"}${args.reproducible ? ", reproducible" : ""})\n`,
      );
      return EXIT_OK;
    }
    if (args.command === "clean") {
      const targets = cleanTargets(config, projectRoot);
      for (const target of targets) await io.remove(target);
      io.stdout.write(`forme clean: removed ${targets.length} configured path${targets.length === 1 ? "" : "s"}\n`);
      return EXIT_OK;
    }

    const result = await orchestrator.runOnce(pipeline, {
      cancellation: options.cancellation,
    });
    if (result.outcome === "success") {
      const outputs = Object.keys(result.outputs).sort().join(", ") || "none";
      const count = result.stages.length;
      if (args.reportPath !== null) {
        const reportPath = isAbsolute(args.reportPath)
          ? args.reportPath
          : resolve(projectRoot, args.reportPath);
        await io.writeFile(reportPath, buildReport(config, result));
      }
      if (args.deployInput !== null) {
        const deployInput = isAbsolute(args.deployInput)
          ? args.deployInput
          : resolve(projectRoot, args.deployInput);
        await materializeDeployInput(result.outputs, deployInput, projectRoot);
      }
      io.stdout.write(
        `forme build: ${safeAscii(config.name)} success (${count} stage${count === 1 ? "" : "s"}; outputs: ${safeAscii(outputs)}; build: ${safeAscii(String(result.buildId))})\n`,
      );
      return EXIT_OK;
    }
    for (const error of result.errors) {
      diagnostic(io, error.code, `${error.instanceId} (${error.stageName}): ${error.message}`);
    }
    return result.outcome === "cancelled" ? EXIT_CANCELLED : EXIT_BUILD_FAILED;
  } catch (error) {
    if (options.cancellation?.cancelled === true) {
      diagnostic(io, "E_CANCELLED", options.cancellation.reason ?? "command cancelled");
      return EXIT_CANCELLED;
    }
    const entries = configErrorEntries(error);
    if (entries !== null) {
      for (const entry of entries) {
        diagnostic(io, entry.code, `${entry.path}: ${entry.message}`);
      }
    } else {
      diagnostic(io, "E_CONFIG", message(error));
    }
    return EXIT_USAGE_OR_CONFIG;
  } finally {
    try {
      if (orchestrator !== null) await orchestrator.dispose();
    } finally {
      io.chdir(originalCwd);
    }
  }
}

function invocation(parsed: ParseResult): ParsedArgs {
  const command = parsed.commandPath[1];
  if (command !== "build" && command !== "check" && command !== "clean" && command !== "watch") {
    throw new Error("a build, check, clean, or watch command is required");
  }
  const config = parsed.flags["config"];
  const report = parsed.flags["report"];
  const port = parsed.flags["port"] ?? 3000;
  const debounceMs = parsed.flags["debounce"] ?? 200;
  if (typeof port !== "number" || !Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error("--port must be an integer from 1 through 65535");
  }
  if (typeof debounceMs !== "number" || !Number.isInteger(debounceMs) || debounceMs < 0 || debounceMs > 60_000) {
    throw new Error("--debounce must be an integer from 0 through 60000");
  }
  return {
    command,
    configPath: typeof config === "string" ? config : null,
    reproducible: parsed.flags["reproducible"] === true,
    reportPath: typeof report === "string" ? report : null,
    port,
    debounceMs,
    deployInput: typeof parsed.flags["deploy-input"] === "string" ? parsed.flags["deploy-input"] : null,
  };
}

function deployInvocation(
  parsed: ParseResult,
  cwd: string,
  cancellation?: CancellationToken,
): DeployInvocation {
  const manifest = parsed.flags["manifest"];
  const target = parsed.flags["target"];
  const targetConfig = parsed.flags["target-config"];
  const retry = parsed.flags["retry"] ?? 3;
  if (typeof manifest !== "string" || (target !== "fs" && target !== "github-pages") || typeof targetConfig !== "string") {
    throw new Error("deploy requires --manifest, --target, and --target-config");
  }
  if (typeof retry !== "number" || !Number.isSafeInteger(retry) || retry < 0 || retry > 10) {
    throw new Error("--retry must be an integer from 0 through 10");
  }
  let content: DeployInvocation["content"];
  if (typeof parsed.flags["content-dir"] === "string") {
    content = { kind: "directory", path: parsed.flags["content-dir"] };
  } else if (typeof parsed.flags["content-bundle"] === "string") {
    content = { kind: "bundle", path: parsed.flags["content-bundle"] };
  } else if (typeof parsed.flags["content-inline-fd"] === "number") {
    content = { kind: "inline", fd: parsed.flags["content-inline-fd"] };
  } else {
    throw new Error("deploy requires exactly one content store");
  }
  const controller = new AbortController();
  cancellation?.onCancel(() => controller.abort());
  const bootstrap = parsed.flags["bootstrap-ownership"];
  const previous = parsed.flags["previous"];
  return Object.freeze({
    cwd,
    manifestPath: manifest,
    content,
    target,
    targetConfigPath: targetConfig,
    ...(typeof bootstrap === "string" ? { bootstrapOwnershipPath: bootstrap } : {}),
    ...(typeof previous === "string" ? { previousPath: previous } : {}),
    dryRun: parsed.flags["dry-run"] === true,
    retryLimit: retry,
    signal: controller.signal,
  });
}

async function runWatch(
  config: PipelineConfig,
  pipeline: Pipeline,
  orchestrator: Orchestrator,
  projectRoot: string,
  args: ParsedArgs,
  io: CliIO,
  options: RunCliOptions,
  services: CliServices,
): Promise<number> {
  let server: DevServer | null = null;
  let session: ReturnType<Orchestrator["watch"]> | null = null;
  try {
    server = await services.startDevServer({ port: args.port });
    const ignored = [
      resolve(projectRoot, ".git"),
      resolve(projectRoot, "node_modules"),
      ...cleanTargets(config, projectRoot),
    ];
    session = orchestrator.watch(pipeline, {
      changes: services.watchProject(projectRoot, ignored),
      debounceMs: args.debounceMs,
      cancellation: options.cancellation,
    });
    io.stdout.write(`forme watch: ${safeAscii(server.address.url)} (${safeAscii(config.name)}; debounce: ${args.debounceMs}ms)\n`);

    for await (const result of session.results()) {
      if (result.outcome === "success") {
        try {
          const snapshot = snapshotFromOutputs(String(result.buildId), result.outputs);
          server.publish(snapshot);
          io.stdout.write(`forme watch: ${safeAscii(config.name)} ready (build: ${safeAscii(String(result.buildId))})\n`);
        } catch (error) {
          const detail = message(error);
          server.publishFailure({ message: detail });
          diagnostic(io, "E_PREVIEW", detail);
        }
        continue;
      }
      if (result.outcome === "cancelled" && options.cancellation?.cancelled) break;
      const detail = watchFailure(result);
      server.publishFailure({ message: detail });
      for (const error of result.errors) {
        diagnostic(io, error.code, `${error.instanceId} (${error.stageName}): ${error.message}`);
      }
    }
    return options.cancellation?.cancelled ? EXIT_CANCELLED : EXIT_OK;
  } finally {
    if (session !== null) await session.stop();
    if (server !== null) await server.close();
  }
}

function watchFailure(result: RunResult): string {
  if (result.errors.length === 0) return `build ${result.outcome}`;
  return result.errors.map(error => `${error.code}: ${error.message}`).join("\n");
}

function buildReport(config: PipelineConfig, result: Awaited<ReturnType<Orchestrator["runOnce"]>>): string {
  const outputs: Record<string, unknown> = {};
  for (const name of Object.keys(result.outputs).sort()) {
    outputs[name] = summarizeOutput(result.outputs[name]);
  }
  return `${JSON.stringify({
    schemaVersion: 1,
    pipeline: config.name,
    outcome: result.outcome,
    buildId: result.buildId,
    reproducible: config.settings.reproducibleBuild,
    stages: result.stages.map(stage => ({
      instanceId: stage.instanceId,
      stageName: stage.stageName,
      outcome: stage.outcome,
      itemsConsumed: stage.itemsConsumed,
      itemsProduced: stage.itemsProduced,
      cacheHits: stage.cacheHits,
      cacheMisses: stage.cacheMisses,
      errorCount: stage.errorCount,
      inputRevision: stage.inputRevision,
      outputRevision: stage.outputRevision,
      externalStateRevision: stage.externalStateRevision,
      inputChanged: stage.inputChanged,
    })),
    outputs,
  }, null, 2)}\n`;
}

function summarizeOutput(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(summarizeOutput);
  if (typeof value !== "object" || value === null) return { kind: typeof value };
  const candidate = value as {
    variant?: unknown;
    files?: unknown;
    manifest?: unknown;
  };
  if (
    typeof candidate.files !== "object" || candidate.files === null ||
    typeof candidate.manifest !== "object" || candidate.manifest === null
  ) {
    return { kind: "object" };
  }
  const files = candidate.files as Record<string, unknown>;
  return {
    kind: "DeployArtifact",
    variant: canonicalReportValue(candidate.variant ?? null),
    manifest: canonicalReportValue(candidate.manifest),
    files: Object.keys(files).sort().map(path => {
      const bytes = files[path];
      if (!(bytes instanceof Uint8Array)) return { path, byteLength: null, sha256: null };
      return {
        path,
        byteLength: bytes.byteLength,
        sha256: createHash("sha256").update(bytes).digest("hex"),
      };
    }),
  };
}

/** Keep report bytes independent of live-stage versus checkpoint object order. */
function canonicalReportValue(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonicalReportValue);
  if (typeof value !== "object" || value === null) return value;
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== Object.prototype && prototype !== null) return value;

  const result: Record<string, unknown> = {};
  for (const key of Object.keys(value).sort()) {
    result[key] = canonicalReportValue((value as Record<string, unknown>)[key]);
  }
  return result;
}

async function resolveConfigPath(
  explicit: string | null,
  cwd: string,
  io: CliIO,
): Promise<string> {
  if (explicit !== null) {
    const path = isAbsolute(explicit) ? explicit : resolve(cwd, explicit);
    await io.access(path);
    return path;
  }
  for (const name of DEFAULT_CONFIG_NAMES) {
    const candidate = resolve(cwd, name);
    try {
      await io.access(candidate);
      return candidate;
    } catch (error) {
      if (isMissingPath(error)) continue;
      throw error;
    }
  }
  throw new Error(`no Forme config found in ${cwd}`);
}

function cleanTargets(config: PipelineConfig, projectRoot: string): readonly string[] {
  const candidates: string[] = [];
  if (config.settings.cacheDir !== null) candidates.push(config.settings.cacheDir);

  for (const spec of config.stages) {
    if (isStageRef(spec.stage) || spec.stage.produces.name !== "DeployArtifact") continue;
    if (typeof spec.config !== "object" || spec.config === null) continue;
    const outDir = (spec.config as { outDir?: unknown }).outDir;
    if (typeof outDir === "string" && outDir.length !== 0) candidates.push(outDir);
  }

  const unique = new Set<string>();
  for (const candidate of candidates) {
    const target = resolve(projectRoot, candidate);
    const rel = relative(projectRoot, target);
    if (
      rel === "" || rel === "." || rel === ".." ||
      rel.startsWith("../") || rel.startsWith("..\\") || isAbsolute(rel)
    ) {
      throw new Error(`refusing to clean unsafe path ${JSON.stringify(candidate)} outside the project`);
    }
    unique.add(target);
  }
  return [...unique].sort();
}

function projectCacheRoot(config: PipelineConfig, projectRoot: string): string | null {
  const candidate = config.settings.cacheDir;
  if (candidate === null) return null;
  const target = resolve(projectRoot, candidate);
  const rel = relative(projectRoot, target);
  if (
    rel === "" || rel === "." || rel === ".." ||
    rel.startsWith("../") || rel.startsWith("..\\") || isAbsolute(rel)
  ) {
    throw new Error(`refusing to use unsafe cache path ${JSON.stringify(candidate)} outside the project`);
  }
  return target;
}

function diagnostic(io: CliIO, code: string, value: string): void {
  io.stderr.write(`forme: ${safeAscii(code, 128)}: ${safeAscii(value)}\n`);
}

function safeAscii(value: string, limit = 4096): string {
  let result = "";
  for (const character of value) {
    const point = character.codePointAt(0)!;
    const rendered = point >= 0x20 && point <= 0x7e
      ? character
      : `\\u{${point.toString(16)}}`;
    if (result.length + rendered.length > limit - 3) return `${result}...`;
    result += rendered;
  }
  return result;
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function isMissingPath(error: unknown): boolean {
  return typeof error === "object" && error !== null &&
    (error as { code?: unknown }).code === "ENOENT";
}

function configErrorEntries(error: unknown): ConfigError["errors"] | null {
  if (error instanceof ConfigError) return error.errors;
  if (typeof error !== "object" || error === null || !Array.isArray((error as { errors?: unknown }).errors)) {
    return null;
  }
  const entries = (error as { errors: unknown[] }).errors;
  if (!entries.every(entry =>
    typeof entry === "object" && entry !== null &&
    typeof (entry as { path?: unknown }).path === "string" &&
    typeof (entry as { code?: unknown }).code === "string" &&
    typeof (entry as { message?: unknown }).message === "string")) {
    return null;
  }
  return entries as unknown as ConfigError["errors"];
}

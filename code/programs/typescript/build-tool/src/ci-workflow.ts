import { diffCommits } from "./gitexec.js";

export const CI_WORKFLOW_PATH = ".github/workflows/ci.yml";

export type CIWorkflowChange = {
  toolchains: Set<string>;
  requiresFullRebuild: boolean;
};

const TOOLCHAIN_MARKERS: Record<string, string[]> = {
  python: [
    "needs_python", "setup-python", "python-version", "setup-uv",
    "python --version", "uv --version", "pytest",
    "set up python", "install uv",
  ],
  ruby: [
    "needs_ruby", "setup-ruby", "ruby-version", "bundler",
    "gem install bundler", "ruby --version", "bundle --version",
    "set up ruby", "install bundler",
  ],
  go: ["needs_go", "setup-go", "go-version", "go version", "set up go"],
  typescript: [
    "needs_typescript", "setup-node", "node-version", "npm install -g jest",
    "node --version", "npm --version", "set up node",
  ],
  rust: [
    "needs_rust", "rust-toolchain", "cargo", "rustc", "tarpaulin",
    "wasm32-unknown-unknown", "set up rust", "install cargo-tarpaulin",
  ],
  elixir: [
    "needs_elixir", "setup-beam", "elixir-version", "otp-version",
    "elixir --version", "mix --version", "set up elixir",
  ],
  lua: [
    "needs_lua", "gh-actions-lua", "gh-actions-luarocks", "luarocks",
    "lua -v", "luaversion", "msvc", "set up lua", "set up luarocks", "setup_lua.py",
    "pinned lua", "lua_bin", "lua-5.4.7", "path: .lua",
  ],
  perl: ["needs_perl", "cpanm", "perl --version", "install cpanm"],
  haskell: [
    "needs_haskell", "haskell-actions/setup", "ghc-version", "cabal-version",
    "ghc --version", "cabal --version", "set up haskell",
  ],
  java: [
    "needs_java", "setup-java", "java-version", "java --version",
    "temurin", "set up jdk", "set up gradle", "setup-gradle",
    "disable long-lived gradle services",
    "gradle_opts", "org.gradle.daemon", "org.gradle.vfs.watch",
  ],
  kotlin: [
    "needs_kotlin", "setup-java", "java-version",
    "temurin", "set up jdk", "set up gradle", "setup-gradle",
    "disable long-lived gradle services",
    "gradle_opts", "org.gradle.daemon", "org.gradle.vfs.watch",
  ],
  dotnet: [
    "needs_dotnet", "setup-dotnet", "dotnet-version", "dotnet --version",
    "set up .net",
  ],
};

const UNSAFE_MARKERS = [
  "./build-tool",
  "build-tool.exe",
  "-detect-languages",
  "-emit-plan",
  "-force",
  "-plan-file",
  "-validate-build-files",
  "actions/checkout",
  "build-plan",
  "cancel-in-progress:",
  "concurrency:",
  "diff-base",
  "download-artifact",
  "event_name",
  "fetch-depth",
  "git fetch origin main",
  "git_ref",
  "is_main",
  "matrix:",
  "permissions:",
  "pr_base_ref",
  "pull_request:",
  "push:",
  "runs-on:",
  "strategy:",
  "upload-artifact",
];

/**
 * How long one git run may take before ci.yml counts as unreadable. A
 * configuration include that names a FIFO blocks git forever.
 */
export const DIFF_TIMEOUT_MS = 30_000;

/**
 * The answer when ci.yml's patch cannot be read: every toolchain and a full
 * rebuild. Callers ask only after git listed ci.yml as changed, so "could
 * not read it" must never read as "nothing changed".
 */
export function unreadableCIWorkflowChange(): CIWorkflowChange {
  return { toolchains: new Set(Object.keys(TOOLCHAIN_MARKERS)), requiresFullRebuild: true };
}

export function analyzeCIWorkflowChanges(
  root: string,
  diffBase: string,
  timeoutMs: number = DIFF_TIMEOUT_MS,
): CIWorkflowChange {
  const patch = getFileDiff(root, diffBase, CI_WORKFLOW_PATH, timeoutMs);
  if (patch === null || patch.length === 0) {
    return unreadableCIWorkflowChange();
  }
  return analyzeCIWorkflowPatch(patch);
}

export function analyzeCIWorkflowPatch(patch: string): CIWorkflowChange {
  const toolchains = new Set<string>();
  let hunk: string[] = [];

  const flush = (): CIWorkflowChange | null => {
    const { toolchains: hunkToolchains, unsafe } = classifyHunk(hunk);
    hunk = [];
    if (unsafe) {
      return { toolchains: new Set<string>(), requiresFullRebuild: true };
    }
    for (const toolchain of hunkToolchains) {
      toolchains.add(toolchain);
    }
    return null;
  };

  for (const line of patch.split("\n")) {
    if (line.startsWith("@@")) {
      const result = flush();
      if (result) {
        return result;
      }
      continue;
    }

    if (
      line.startsWith("diff --git ") ||
      line.startsWith("index ") ||
      line.startsWith("--- ") ||
      line.startsWith("+++ ")
    ) {
      continue;
    }

    hunk.push(line);
  }

  const result = flush();
  if (result) {
    return result;
  }
  return { toolchains, requiresFullRebuild: false };
}

export function sortedToolchains(toolchains: Set<string>): string[] {
  return Array.from(toolchains).sort();
}

function classifyHunk(lines: string[]): { toolchains: Set<string>; unsafe: boolean } {
  const hunkToolchains = new Set<string>();
  const changedToolchains = new Set<string>();
  const changedLines: string[] = [];

  for (const line of lines) {
    if (line.length === 0 || !isDiffLine(line)) {
      continue;
    }

    const content = line.slice(1).trim();
    for (const toolchain of detectToolchains(content)) {
      hunkToolchains.add(toolchain);
    }

    if (!isChangedLine(line)) {
      continue;
    }
    if (content.length === 0 || content.startsWith("#")) {
      continue;
    }

    changedLines.push(content);
    for (const toolchain of detectToolchains(content)) {
      changedToolchains.add(toolchain);
    }
  }

  if (changedLines.length === 0) {
    return { toolchains: new Set<string>(), unsafe: false };
  }

  let resolvedToolchains = changedToolchains;
  if (resolvedToolchains.size === 0) {
    if (hunkToolchains.size !== 1) {
      return { toolchains: new Set<string>(), unsafe: true };
    }
    resolvedToolchains = hunkToolchains;
  }

  for (const content of changedLines) {
    if (touchesSharedCIBehavior(content)) {
      return { toolchains: new Set<string>(), unsafe: true };
    }
    if (detectToolchains(content).size > 0) {
      continue;
    }
    if (isToolchainScopedStructuralLine(content)) {
      continue;
    }
    return { toolchains: new Set<string>(), unsafe: true };
  }

  return { toolchains: resolvedToolchains, unsafe: false };
}

function detectToolchains(content: string): Set<string> {
  const found = new Set<string>();
  const normalized = content.toLowerCase();

  for (const [toolchain, markers] of Object.entries(TOOLCHAIN_MARKERS)) {
    if (markers.some((marker) => normalized.includes(marker))) {
      found.add(toolchain);
    }
  }

  return found;
}

function touchesSharedCIBehavior(content: string): boolean {
  const normalized = content.toLowerCase();
  return UNSAFE_MARKERS.some((marker) => normalized.includes(marker));
}

function isToolchainScopedStructuralLine(content: string): boolean {
  return [
    "if:",
    "if ",
    "run:",
    "id:",
    "uses:",
    "shell:",
    "with:",
    "key:",
    "path:",
    "env:",
    "{",
    "}",
    "else",
    "fi",
    "then",
    "printf ",
    "echo ",
    "curl ",
    "brew ",
    "sudo apt-get ",
    "powershell ",
    "call ",
    "cd ",
  ].some((prefix) => content.startsWith(prefix));
}

function isDiffLine(line: string): boolean {
  return line.startsWith(" ") || isChangedLine(line);
}

function isChangedLine(line: string): boolean {
  return line.startsWith("+") || line.startsWith("-");
}

/**
 * ci.yml's patch against diffBase, or null when it cannot be read: git
 * failed (a missing blob, which the hardened git never fetches), timed out,
 * or described the change without a hunk.
 */
export function getFileDiff(
  root: string,
  diffBase: string,
  relativePath: string,
  timeoutMs: number = DIFF_TIMEOUT_MS,
): string | null {
  for (const mergeBase of [true, false]) {
    const result = diffCommits(root, diffBase, "HEAD", ["--unified=0"], {
      paths: [relativePath],
      mergeBase,
      timeoutMs,
    });
    if (result.timedOut) {
      return null;
    }
    if (!result.ok) {
      continue; // Try the two-dot form.
    }
    const patch = result.stdout.toString("utf-8");
    return isReadablePatch(patch) ? patch : null;
  }
  return null;
}

/**
 * Whether a patch is empty or carries hunks this module can classify. A
 * file header with no "@@" hunk means git described the change some other
 * way ("Binary files ... differ", a mode change); reading that as "no
 * changed lines" would select no toolchain for a real edit.
 *
 * ```
 * ""                                      -> true  (no change)
 * "diff --git a/x b/x\n...@@ -1 +1 @@\n"  -> true
 * "diff --git a/x b/x\nBinary files ..."  -> false
 * ```
 */
export function isReadablePatch(patch: string): boolean {
  return patch.length === 0 || patch.startsWith("@@ ") || patch.includes("\n@@ ");
}

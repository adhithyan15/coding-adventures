# ============================================================================
# typescript_binary.star — Build rule for TypeScript executable programs
# ============================================================================
#
# TypeScript programs run via Node.js, but unlike plain JavaScript, TypeScript
# needs a compilation or transformation step. In this monorepo, we use two
# approaches:
#
#   1. Development: tsx or ts-node runs TypeScript directly (JIT transform)
#   2. Production: tsc compiles to JavaScript, then node runs the output
#
# For the build system there is no separate compilation step: Vitest transforms
# the TypeScript it tests on the fly.
#
# TypeScript programs live under code/programs/typescript/<name>/ and have
# a conventional entry point at src/index.ts.
#
# EXAMPLE BUILD FILE
# ------------------
#   load("//rules:typescript_binary.star", "ts_binary")
#
#   ts_binary(
#       name = "playground",
#       srcs = ["src/**/*.ts"],
#       deps = ["typescript/starlark-vm", "typescript/parser"],
#       entry_point = "src/index.ts",
#   )
#
# ============================================================================

def ts_binary(name, srcs = [], deps = [], entry_point = "src/index.ts"):
    # Register a TypeScript binary (executable program) target.
    #
    # TypeScript binaries run via Node.js with tsx for TypeScript support.
    # The rule's commands are:
    #     npm ci --quiet                                  — install exactly
    #                                                       what the lockfile says
    #     npm exec --offline -- vitest run --coverage     — run the tests with
    #                                                       Vitest, downloading
    #                                                       nothing
    #
    # `--offline` guarantees only that nothing is downloaded. If the lockfile
    # does not install Vitest, npm may still run a copy from its local cache.
    #
    # `npm install` and `npx` are avoided on purpose: the first may rewrite the
    # lockfile, and the second may download a package that is not installed.
    # These are the same commands the Go build tool runs for a ts_binary today.
    # The program itself is not started by the build.
    #
    # Args:
    #     name: The program name, matching the directory under
    #           code/programs/typescript/. For example, "playground" maps to
    #           code/programs/typescript/playground/.
    #
    #     srcs: File paths or glob patterns for change detection.
    #           Typical: ["src/**/*.ts", "package.json"]
    #
    #           Track package.json because dependency changes should trigger
    #           a rebuild even if TypeScript source hasn't changed.
    #
    #     deps: Dependencies as "language/package-name" strings.
    #           Examples:
    #               ["typescript/starlark-vm"]
    #               ["typescript/parser", "typescript/lexer"]
    #
    #           IMPORTANT: Same transitive dep rule as ts_library — list ALL
    #           transitive file: dependencies directly. npm ci doesn't
    #           recursively install file: deps' own file: deps. This list is
    #           metadata only and installs nothing (see #24104).
    #
    #     entry_point: The program's main TypeScript file. Defaults to
    #           "src/index.ts" — the standard convention for TypeScript
    #           packages in this monorepo. It is recorded as metadata; no
    #           build command runs it.
    #
    #           Examples:
    #               "src/index.ts"     — standard entry point
    #               "src/cli.ts"       — CLI-specific entry point
    #               "src/main.ts"      — alternative main file
    return {
        # "ts_binary" names the rule. "commands" is what runs:
        #   - npm ci for reproducible dependency installation
        #   - tests with Vitest, no download (npm may resolve it from its cache)
        "rule": "ts_binary",
        "name": name,
        "srcs": srcs,
        "deps": deps,
        "entry_point": entry_point,
        "commands": [
            {"type": "cmd", "program": "npm", "args": ["ci", "--quiet"]},
            {"type": "cmd", "program": "npm", "args": ["exec", "--offline", "--", "vitest", "run", "--coverage"]},
        ],
    }

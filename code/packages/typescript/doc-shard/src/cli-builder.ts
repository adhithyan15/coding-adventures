// REPO01 keeps the published names of the five option-led commands. CLI
// Builder owns flag recognition, the one-command rule and positional arity.
import { Parser, SpecLoader } from "@coding-adventures/cli-builder/dist/core.js";
import type { DocShardArgumentParser } from "./operations.js";

type ParseArguments = (spec: SpecLoader, argv: string[]) => ReturnType<Parser["parse"]>;
const parseArguments: ParseArguments = (spec, argv) => new Parser(spec, argv).parse();

const program = "doc-shard-cli";
const modes = [
  ["shard", "Split a registered document"],
  ["unshard", "Rebuild a registered document"],
  ["check", "Check one registered document or every plan"],
  ["backlog-id", "Allocate an identifier for a backlog subject"],
  ["list", "Print the inputs to a CI shard guard"],
] as const;

const spec = new SpecLoader(JSON.stringify({
  cli_builder_spec_version: "1.0",
  name: program,
  description: "Manage the shards of registered documents",
  builtin_flags: { help: false, version: false },
  flags: modes.map(([id, description]) => ({ id, description, long: id, type: "boolean" })),
  mutually_exclusive_groups: [{ id: "mode", flag_ids: modes.map(([id]) => id), required: true }],
  arguments: [{
    id: "operand",
    name: "OPERAND",
    description: "Value for the selected command",
    type: "string",
    required: false,
  }],
}));

export function parseDocShardCommand(
  args: readonly string[], parse: ParseArguments = parseArguments,
): ReturnType<DocShardArgumentParser> {
  // The legacy syntax consumes argv[0] as a mode and argv[1] as literal
  // data. Terminate flag parsing after the first word so a backlog subject
  // such as "--help" or "--" keeps its original meaning.
  const [first, ...rest] = args;
  const argv = first === undefined ? [program] : [program, first, "--"].concat(rest);
  try {
    const parsed = parse(spec, argv);
    if (!("flags" in parsed)) return undefined;

    const mode = modes.find(([id]) => parsed.flags[id] === true)?.[0];
    const { operand } = parsed.arguments;
    if (mode === undefined) return undefined;
    if (mode === "check") return typeof operand === "string" ? { mode, operand } : { mode };
    if (mode === "list") {
      return operand === "append-only-globs" || operand === "render-targets"
        ? { mode, operand }
        : undefined;
    }
    return typeof operand === "string" ? { mode, operand } : undefined;
  } catch (error) {
    // The name is part of CLI Builder's error surface. Checking it also
    // works when the parser is linked as a separately built copy.
    if (error instanceof Error && error.name === "ParseErrors") return undefined;
    throw error;
  }
}

const checkoutSpec = new SpecLoader(JSON.stringify({
  cli_builder_spec_version: "1.0",
  name: program,
  description: "Choose a document shard checkout, then a command",
  builtin_flags: { help: false, version: false },
  flags: [{ id: "checkout", long: "checkout", description: "Destination checkout binding file", type: "string", required: true }],
  arguments: [{
    id: "command", name: "COMMAND", description: "The documented command and its operand",
    type: "string", variadic: true, variadic_max: 2, required: true,
  }],
}));

export function parseCheckoutCommand(
  args: readonly string[], parse: ParseArguments = parseArguments,
): { path: string; command: readonly string[] } | undefined {
  try {
    const parsed = parse(checkoutSpec, [program, ...args]);
    if (!("flags" in parsed)) return undefined;
    const path = parsed.flags.checkout;
    const command = parsed.arguments.command;
    if (typeof path !== "string" || path.length === 0 || !Array.isArray(command) ||
        !command.every((word): word is string => typeof word === "string") ||
        parseDocShardCommand(command, parse) === undefined) return undefined;
    return { path, command };
  } catch (error) {
    if (error instanceof Error && error.name === "ParseErrors") return undefined;
    throw error;
  }
}

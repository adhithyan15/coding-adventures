/**
 * The command line of `test-bootstrap`, written down as data (TF01b section 2).
 *
 * `typescript/cli-builder` reads this and does the parsing: flag names, types,
 * closed lists of values, `--help` and `--version`.  It is CLI Builder's own
 * JSON format, so its loader validates it before the first argument is read.
 *
 * `--reporter`, `--filter`, `--bail` and `--timeout` are accepted and have no
 * effect yet, as before the move out of test-bootstrap (TF01b section 3).
 */
export const CLI_SPEC = Object.freeze({
  cli_builder_spec_version: "1.0",
  name: "test-bootstrap",
  display_name: "Test Bootstrap",
  description: "Zero-dependency Level 0 bootstrap harness, TFV runner, and pure Level 1 matchers",
  version: "0.2.0",
  parsing_mode: "gnu",
  builtin_flags: { help: true, version: true },
  flags: [
    {
      id: "seed",
      short: "s",
      long: "seed",
      description: "Deterministic PRNG seed for the self-corpus order",
      type: "integer",
      default: 0,
    },
    {
      id: "sabotage",
      long: "sabotage",
      description: "Fault injection: test files accept only never-pass, the self-corpus only always-pass",
      type: "enum",
      default: "none",
      enum_values: ["none", "always-pass", "never-pass", "invert", "timeout", "crash"],
    },
    {
      id: "reporter",
      short: "r",
      long: "reporter",
      description: "Output reporter format (tap, spec, summary)",
      type: "enum",
      default: "tap",
      enum_values: ["tap", "spec", "summary"],
    },
    {
      id: "filter",
      short: "f",
      long: "filter",
      description: "Regular expression pattern to filter test cases by name",
      type: "string",
    },
    {
      id: "bail",
      short: "b",
      long: "bail",
      description: "Stop execution immediately on the first test failure",
      type: "boolean",
      default: false,
    },
    {
      id: "timeout",
      short: "t",
      long: "timeout",
      description: "Per-test execution timeout in milliseconds",
      type: "integer",
      default: 5000,
    },
    {
      id: "self-corpus",
      long: "self-corpus",
      description: "Force execution of canonical test-bootstrap-v1 self-corpus",
      type: "boolean",
      default: false,
    },
  ],
  arguments: [
    {
      id: "files",
      display_name: "FILES",
      description: "Paths of test files to execute",
      type: "string",
      required: false,
      variadic: true,
      variadic_min: 0,
    },
  ],
});

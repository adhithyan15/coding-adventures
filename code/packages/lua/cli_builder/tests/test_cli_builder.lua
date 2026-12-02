-- Tests for cli_builder
-- =======================
--
-- Comprehensive test suite for the CLI Builder package.
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).
--
-- Coverage:
--   - Module loads and exposes the public API
--   - TokenClassifier: all token kinds
--   - SpecLoader: valid spec, missing required fields, invalid type
--   - HelpGenerator: basic help text
--   - Parser: flags, subcommands, positionals, defaults, help, version, errors

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local cli = require("coding_adventures.cli_builder")

-- ============================================================================
-- Test spec helpers
-- ============================================================================

local ECHO_SPEC = {
  cli_builder_spec_version = "1.0",
  name        = "echo",
  description = "Print text to stdout",
  version     = "1.0.0",
  builtin_flags = { help = true, version = true },
  flags = {
    {
      id = "newline", short = "n", long = "newline",
      description = "Suppress newline", type = "boolean",
    },
    {
      id = "count", short = "c", long = "count",
      description = "Repeat count", type = "integer",
      default = 1,
    },
  },
  arguments = {
    { id = "string", display_name = "STRING", description = "Text to print",
      required = true, variadic = true },
  },
  commands = {},
}

local GIT_SPEC = {
  cli_builder_spec_version = "1.0",
  name        = "git",
  description = "The git version control system",
  version     = "2.40.0",
  builtin_flags = { help = true, version = true },
  global_flags = {
    { id = "verbose", short = "v", long = "verbose", description = "Verbose output", type = "boolean" },
  },
  flags = {},
  arguments = {},
  commands = {
    {
      name = "commit",
      description = "Record changes to the repository",
      flags = {
        { id = "message", short = "m", long = "message",
          description = "Commit message", type = "string", required = true },
        { id = "amend", long = "amend", description = "Amend last commit", type = "boolean" },
      },
      arguments = {},
      commands = {},
    },
    {
      name = "remote",
      description = "Manage remote repositories",
      flags = {},
      arguments = {},
      commands = {
        {
          name = "add",
          description = "Add a remote",
          flags = {},
          arguments = {
            { id = "name", display_name = "NAME", description = "Remote name", required = true },
            { id = "url",  display_name = "URL",  description = "Remote URL",  required = true },
          },
          commands = {},
        },
      },
    },
  },
}

local ENUM_SPEC = {
  cli_builder_spec_version = "1.0",
  name = "format",
  description = "Format converter",
  flags = {
    { id = "output", short = "o", long = "output",
      description = "Output format", type = "enum",
      enum_values = { "json", "csv", "xml" },
    },
  },
  arguments = {},
  commands = {},
}

local TOKEN_FLAGS = {
  { id="verbose", short="v", long="verbose", single_dash_long=nil, type="boolean" },
  { id="output",  short="o", long="output",  single_dash_long=nil, type="string"  },
  { id="count",   short="c", long="count",   single_dash_long=nil, type="count"   },
  { id="cp",      short=nil, long=nil,       single_dash_long="classpath", type="string" },
}

local function make_echo_spec()
  return cli.SpecLoader.load_table(ECHO_SPEC)
end

local suite = Harness.Suite.new()

-- ============================================================================
-- Module API
-- ============================================================================

suite:add("module/loads-successfully", function()
  expect(cli).to_be_defined()
  return Verdict.pass()
end)

suite:add("module/exposes-token-classifier", function()
  expect(cli.TokenClassifier).to_be_defined()
  return Verdict.pass()
end)

suite:add("module/exposes-spec-loader", function()
  expect(cli.SpecLoader).to_be_defined()
  return Verdict.pass()
end)

suite:add("module/exposes-help-generator", function()
  expect(cli.HelpGenerator).to_be_defined()
  return Verdict.pass()
end)

suite:add("module/exposes-parser", function()
  expect(cli.Parser).to_be_defined()
  return Verdict.pass()
end)

suite:add("module/exposes-parse-table", function()
  expect(type(cli.parse_table)).to_be("function")
  return Verdict.pass()
end)

-- ============================================================================
-- TokenClassifier
-- ============================================================================

suite:add("token-classifier/double-dash-is-end-of-flags", function()
  local t = cli.TokenClassifier.classify("--", TOKEN_FLAGS)
  expect(t.kind).to_be("end_of_flags")
  return Verdict.pass()
end)

suite:add("token-classifier/long-flag", function()
  local t = cli.TokenClassifier.classify("--verbose", TOKEN_FLAGS)
  expect(t.kind).to_be("long_flag")
  expect(t.name).to_be("verbose")
  return Verdict.pass()
end)

suite:add("token-classifier/long-flag-value", function()
  local t = cli.TokenClassifier.classify("--output=foo.txt", TOKEN_FLAGS)
  expect(t.kind).to_be("long_flag_value")
  expect(t.name).to_be("output")
  expect(t.value).to_be("foo.txt")
  return Verdict.pass()
end)

suite:add("token-classifier/short-flag", function()
  local t = cli.TokenClassifier.classify("-v", TOKEN_FLAGS)
  expect(t.kind).to_be("short_flag")
  expect(t.char).to_be("v")
  return Verdict.pass()
end)

suite:add("token-classifier/short-flag-value", function()
  local t = cli.TokenClassifier.classify("-ofile.txt", TOKEN_FLAGS)
  expect(t.kind).to_be("short_flag_value")
  expect(t.char).to_be("o")
  expect(t.value).to_be("file.txt")
  return Verdict.pass()
end)

suite:add("token-classifier/stacked-flags", function()
  local t = cli.TokenClassifier.classify("-vc", TOKEN_FLAGS)
  expect(t.kind).to_be("stacked_flags")
  expect(type(t.chars)).to_be("table")
  return Verdict.pass()
end)

suite:add("token-classifier/positional", function()
  local t = cli.TokenClassifier.classify("hello", TOKEN_FLAGS)
  expect(t.kind).to_be("positional")
  expect(t.value).to_be("hello")
  return Verdict.pass()
end)

suite:add("token-classifier/single-dash-is-positional", function()
  local t = cli.TokenClassifier.classify("-", TOKEN_FLAGS)
  expect(t.kind).to_be("positional")
  return Verdict.pass()
end)

suite:add("token-classifier/single-dash-long", function()
  local t = cli.TokenClassifier.classify("-classpath", TOKEN_FLAGS)
  expect(t.kind).to_be("single_dash_long")
  expect(t.name).to_be("classpath")
  return Verdict.pass()
end)

suite:add("token-classifier/unknown-long-flag", function()
  local t = cli.TokenClassifier.classify("--unknown-flag", TOKEN_FLAGS)
  expect(t.kind).to_be("long_flag")
  expect(t.name).to_be("unknown-flag")
  return Verdict.pass()
end)

suite:add("token-classifier/unknown-short-flag", function()
  local t = cli.TokenClassifier.classify("-z", TOKEN_FLAGS)
  expect(t.kind).to_be("unknown_flag")
  return Verdict.pass()
end)

-- ============================================================================
-- SpecLoader
-- ============================================================================

suite:add("spec-loader/loads-valid-spec-table", function()
  local spec = cli.SpecLoader.load_table(ECHO_SPEC)
  expect(type(spec)).to_be("table")
  expect(spec.name).to_be("echo")
  expect(spec.version).to_be("1.0.0")
  return Verdict.pass()
end)

suite:add("spec-loader/normalizes-flags", function()
  local spec = cli.SpecLoader.load_table(ECHO_SPEC)
  expect(#spec.flags).to_be(2)
  local f = spec.flags[1]
  expect(f.id).to_be("newline")
  expect(f.type).to_be("boolean")
  expect(type(f.required)).to_be("boolean")
  expect(type(f.conflicts_with)).to_be("table")
  expect(type(f.requires)).to_be("table")
  return Verdict.pass()
end)

suite:add("spec-loader/normalizes-arguments", function()
  local spec = cli.SpecLoader.load_table(ECHO_SPEC)
  expect(#spec.arguments).to_be(1)
  expect(spec.arguments[1].id).to_be("string")
  expect(spec.arguments[1].variadic).to_be(true)
  return Verdict.pass()
end)

suite:add("spec-loader/applies-default-parsing-mode-gnu", function()
  local spec = cli.SpecLoader.load_table(ECHO_SPEC)
  expect(spec.parsing_mode).to_be("gnu")
  return Verdict.pass()
end)

suite:add("spec-loader/raises-on-missing-name", function()
  expect(function()
    cli.SpecLoader.load_table({
      cli_builder_spec_version = "1.0",
      description = "test"
    })
  end).to_throw()
  return Verdict.pass()
end)

suite:add("spec-loader/raises-on-invalid-spec-version", function()
  expect(function()
    cli.SpecLoader.load_table({
      cli_builder_spec_version = "99.0",
      name = "test", description = "test"
    })
  end).to_throw()
  return Verdict.pass()
end)

suite:add("spec-loader/raises-on-flag-missing-id", function()
  expect(function()
    cli.SpecLoader.load_table({
      cli_builder_spec_version = "1.0",
      name = "test", description = "test",
      flags = { { description = "x", type = "boolean" } }
    })
  end).to_throw()
  return Verdict.pass()
end)

suite:add("spec-loader/raises-on-invalid-flag-type", function()
  expect(function()
    cli.SpecLoader.load_table({
      cli_builder_spec_version = "1.0",
      name = "test", description = "test",
      flags = { { id = "x", description = "y", type = "invalid_type" } }
    })
  end).to_throw()
  return Verdict.pass()
end)

suite:add("spec-loader/raises-on-enum-without-enum-values", function()
  expect(function()
    cli.SpecLoader.load_table({
      cli_builder_spec_version = "1.0",
      name = "test", description = "test",
      flags = { { id = "x", description = "y", type = "enum" } }
    })
  end).to_throw()
  return Verdict.pass()
end)

-- ============================================================================
-- HelpGenerator
-- ============================================================================

suite:add("help-generator/generates-a-string", function()
  local spec = make_echo_spec()
  local text = cli.HelpGenerator.generate(spec, {"echo"})
  expect(type(text)).to_be("string")
  expect(#text).to_be_greater_than(0)
  return Verdict.pass()
end)

suite:add("help-generator/includes-usage-section", function()
  local spec = make_echo_spec()
  local text = cli.HelpGenerator.generate(spec, {"echo"})
  expect(text).to_contain("USAGE")
  return Verdict.pass()
end)

suite:add("help-generator/includes-program-name-in-usage", function()
  local spec = make_echo_spec()
  local text = cli.HelpGenerator.generate(spec, {"echo"})
  expect(text).to_contain("echo")
  return Verdict.pass()
end)

suite:add("help-generator/includes-description-section", function()
  local spec = make_echo_spec()
  local text = cli.HelpGenerator.generate(spec, {"echo"})
  expect(text).to_contain("DESCRIPTION")
  return Verdict.pass()
end)

suite:add("help-generator/includes-options-for-flags", function()
  local spec = make_echo_spec()
  local text = cli.HelpGenerator.generate(spec, {"echo"})
  local has_opts = (text:find("OPTIONS", 1, true) ~= nil)
    or (text:find("newline", 1, true) ~= nil)
    or (text:find("count", 1, true) ~= nil)
  expect(has_opts).to_be(true)
  return Verdict.pass()
end)

suite:add("help-generator/generates-help-for-subcommand", function()
  local git_spec = cli.SpecLoader.load_table(GIT_SPEC)
  local text = cli.HelpGenerator.generate(git_spec, {"git", "commit"})
  expect(type(text)).to_be("string")
  local has_sub = (text:find("commit", 1, true) ~= nil) or (text:find("message", 1, true) ~= nil)
  expect(has_sub).to_be(true)
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — basic flag parsing
-- ============================================================================

suite:add("parser-flags/boolean-flag-newline-sets-true", function()
  local r = cli.parse_table(ECHO_SPEC, {"--newline", "hello"})
  expect(r.type).to_be("result")
  expect(r.flags["newline"]).to_be(true)
  return Verdict.pass()
end)

suite:add("parser-flags/short-boolean-flag-n-sets-true", function()
  local r = cli.parse_table(ECHO_SPEC, {"-n", "hello"})
  expect(r.type).to_be("result")
  expect(r.flags["newline"]).to_be(true)
  return Verdict.pass()
end)

suite:add("parser-flags/integer-flag-count-equals-3", function()
  local r = cli.parse_table(ECHO_SPEC, {"--count=3", "hello"})
  expect(r.type).to_be("result")
  expect(r.flags["count"]).to_be(3)
  return Verdict.pass()
end)

suite:add("parser-flags/short-flag-c-5-takes-next-token", function()
  local r = cli.parse_table(ECHO_SPEC, {"-c", "5", "hello"})
  expect(r.type).to_be("result")
  expect(r.flags["count"]).to_be(5)
  return Verdict.pass()
end)

suite:add("parser-flags/absent-boolean-flag-defaults-to-false", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  expect(r.type).to_be("result")
  expect(r.flags["newline"]).to_be(false)
  return Verdict.pass()
end)

suite:add("parser-flags/absent-integer-flag-uses-spec-default", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  expect(r.type).to_be("result")
  expect(r.flags["count"]).to_be(1)
  return Verdict.pass()
end)

suite:add("parser-flags/tokens-after-double-dash-are-positional", function()
  local r = cli.parse_table(ECHO_SPEC, {"--", "--not-a-flag"})
  expect(r.type).to_be("result")
  expect(r.arguments["string"]).to_be_defined()
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — positional arguments
-- ============================================================================

suite:add("parser-positionals/variadic-argument-collects-all-positionals", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello", "world"})
  expect(r.type).to_be("result")
  expect(type(r.arguments["string"])).to_be("table")
  expect(#r.arguments["string"]).to_be(2)
  expect(r.arguments["string"][1]).to_be("hello")
  expect(r.arguments["string"][2]).to_be("world")
  return Verdict.pass()
end)

suite:add("parser-positionals/required-variadic-argument-error-when-missing", function()
  local r = cli.parse_table(ECHO_SPEC, {})
  expect(r.type).to_be("error")
  local has_error = false
  for _, e in ipairs(r.errors) do
    if e.error_type == "missing_argument" then has_error = true; break end
  end
  expect(has_error).to_be(true)
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — subcommands
-- ============================================================================

suite:add("parser-subcommands/routes-to-commit-subcommand", function()
  local r = cli.parse_table(GIT_SPEC, {"commit", "-m", "Initial commit"})
  expect(r.type).to_be("result")
  expect(type(r.command_path)).to_be("table")
  expect(r.command_path[2]).to_be("commit")
  expect(r.flags["message"]).to_be("Initial commit")
  return Verdict.pass()
end)

suite:add("parser-subcommands/routes-to-nested-subcommand-remote-add", function()
  local r = cli.parse_table(GIT_SPEC, {"remote", "add", "origin", "https://github.com/user/repo"})
  expect(r.type).to_be("result")
  expect(r.command_path[3]).to_be("add")
  expect(r.arguments["name"]).to_be("origin")
  expect(r.arguments["url"]).to_be("https://github.com/user/repo")
  return Verdict.pass()
end)

suite:add("parser-subcommands/global-flags-work-in-subcommand-context", function()
  local r = cli.parse_table(GIT_SPEC, {"--verbose", "commit", "-m", "msg"})
  expect(r.type).to_be("result")
  expect(r.flags["verbose"]).to_be(true)
  return Verdict.pass()
end)

suite:add("parser-subcommands/required-flag-error-in-subcommand", function()
  local r = cli.parse_table(GIT_SPEC, {"commit"})
  expect(r.type).to_be("error")
  local has_error = false
  for _, e in ipairs(r.errors) do
    if e.error_type == "flag_error" and e.message:find("message") then
      has_error = true; break
    end
  end
  expect(has_error).to_be(true)
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — help and version
-- ============================================================================

suite:add("parser-help-version/long-help-returns-help-result", function()
  local r = cli.parse_table(ECHO_SPEC, {"--help"})
  expect(r.type).to_be("help")
  expect(type(r.text)).to_be("string")
  expect(type(r.command_path)).to_be("table")
  return Verdict.pass()
end)

suite:add("parser-help-version/short-h-returns-help-result", function()
  local r = cli.parse_table(ECHO_SPEC, {"-h"})
  expect(r.type).to_be("help")
  return Verdict.pass()
end)

suite:add("parser-help-version/version-returns-version-result", function()
  local r = cli.parse_table(ECHO_SPEC, {"--version"})
  expect(r.type).to_be("version")
  expect(r.version).to_be("1.0.0")
  return Verdict.pass()
end)

suite:add("parser-help-version/help-text-includes-program-name", function()
  local r = cli.parse_table(ECHO_SPEC, {"--help"})
  expect(r.text).to_contain("echo")
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — enum validation
-- ============================================================================

suite:add("parser-enum/valid-enum-value-accepted", function()
  local r = cli.parse_table(ENUM_SPEC, {"--output=json"})
  expect(r.type).to_be("result")
  expect(r.flags["output"]).to_be("json")
  return Verdict.pass()
end)

suite:add("parser-enum/invalid-enum-value-causes-error", function()
  local r = cli.parse_table(ENUM_SPEC, {"--output=pdf"})
  expect(r.type).to_be("error")
  local has_error = false
  for _, e in ipairs(r.errors) do
    if e.error_type == "flag_error" and e.message:find("invalid value") then
      has_error = true; break
    end
  end
  expect(has_error).to_be(true)
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — unknown flags
-- ============================================================================

suite:add("parser-unknown/unknown-long-flag-causes-error", function()
  local r = cli.parse_table(ECHO_SPEC, {"--unknown-flag"})
  expect(r.type).to_be("error")
  local has_error = false
  for _, e in ipairs(r.errors) do
    if e.error_type == "unknown_flag" then has_error = true; break end
  end
  expect(has_error).to_be(true)
  return Verdict.pass()
end)

suite:add("parser-unknown/unknown-short-flag-causes-error", function()
  local r = cli.parse_table(ECHO_SPEC, {"-z"})
  expect(r.type).to_be("error")
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — flag with missing value
-- ============================================================================

suite:add("parser-missing-value/flag-at-end-of-argv-causes-error", function()
  local r = cli.parse_table(ECHO_SPEC, {"--count"})
  expect(r.type).to_be("error")
  local has_error = false
  for _, e in ipairs(r.errors) do
    if e.error_type == "missing_flag_value" then has_error = true; break end
  end
  expect(has_error).to_be(true)
  return Verdict.pass()
end)

-- ============================================================================
-- Parser — result structure
-- ============================================================================

suite:add("parser-result/has-expected-fields", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  expect(r.type).to_be("result")
  expect(type(r.program)).to_be("string")
  expect(type(r.command_path)).to_be("table")
  expect(type(r.flags)).to_be("table")
  expect(type(r.arguments)).to_be("table")
  expect(type(r.explicit_flags)).to_be("table")
  return Verdict.pass()
end)

suite:add("parser-result/program-matches-spec-name", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  expect(r.program).to_be("echo")
  return Verdict.pass()
end)

suite:add("parser-result/command-path-starts-with-program-name", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  expect(r.command_path[1]).to_be("echo")
  return Verdict.pass()
end)

suite:add("parser-result/explicit-flags-lists-explicitly-set-flags", function()
  local r = cli.parse_table(ECHO_SPEC, {"--newline", "hello"})
  expect(r.type).to_be("result")
  local found = false
  for _, id in ipairs(r.explicit_flags) do
    if id == "newline" then found = true; break end
  end
  expect(found).to_be(true)
  return Verdict.pass()
end)

suite:add("parser-result/explicit-flags-excludes-defaulted-flags", function()
  local r = cli.parse_table(ECHO_SPEC, {"hello"})
  local found = false
  for _, id in ipairs(r.explicit_flags) do
    if id == "newline" then found = true; break end
  end
  expect(found).to_be(false)
  return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)

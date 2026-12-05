#!/usr/bin/env lua
--- Standalone CLI runner for the TF01 self-corpus (`test-bootstrap-v1/cases.tfv`).
--
-- Usage:
--   lua bin/self_corpus_runner.lua [--seed <u64>] [--sabotage always-pass]
--
-- Emits TAP v14 to stdout and exits:
--   0  all 85 corpus cases passed
--   1  one or more cases failed, bailed out, or stdout could not be written
--   2  unusable CLI arguments (stdout stays empty)

local raw_script = (arg and arg[0] or "bin/self_corpus_runner.lua"):gsub("\\", "/")
local script_dir = raw_script:match("^(.*)/[^/]+$") or "."
local pkg_root = script_dir .. "/.."
package.path = pkg_root .. "/src/?.lua;" .. pkg_root .. "/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local SelfCorpus = tb.SelfCorpus
local Tfv = tb.Tfv

local cli_args = {}
if type(arg) == "table" then
  for i = 1, #arg do
    cli_args[i] = arg[i]
  end
end

-- Validate CLI flags first so usage errors exit 2 with empty stdout (TF01 8.3).
local options, parse_err = Harness.parse_args(cli_args)
if not options then
  io.stderr:write("test-bootstrap: " .. tostring(parse_err) .. "\n")
  io.stderr:write("usage: self_corpus_runner.lua [--seed <u64>] [--sabotage always-pass]\n")
  os.exit(Harness.USAGE_EXIT, true)
end

local function find_corpus()
  local rel_candidate = pkg_root .. "/../../../specs/fixtures/test-bootstrap-v1/cases.tfv"
  local f = io.open(rel_candidate, "rb")
  if f then
    local data = f:read("a")
    f:close()
    return data
  end
  local dir = "."
  for _ = 1, 12 do
    local p = dir .. "/code/specs/fixtures/test-bootstrap-v1/cases.tfv"
    local fh = io.open(p, "rb")
    if fh then
      local data = fh:read("a")
      fh:close()
      return data
    end
    dir = dir .. "/.."
  end
  return nil
end

local data = find_corpus()
if not data then
  io.stderr:write("test-bootstrap: could not locate code/specs/fixtures/test-bootstrap-v1/cases.tfv\n")
  os.exit(1, true)
end

local records, tfv_err = Tfv.parse_file(data)
if not records then
  io.stderr:write("test-bootstrap: failed to parse cases.tfv: " .. tostring(tfv_err) .. "\n")
  os.exit(1, true)
end

local suite = SelfCorpus.build_suite(records)
local code = Harness.run_main(suite, cli_args)
os.exit(code, true)

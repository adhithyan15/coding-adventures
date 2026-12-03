--- L0 test runner: order, sub-seeds, panic containment, and TAP v14 output
-- (TF01 sections 5, 6, and 8.3).
--
-- Running a Suite:
--
--   ids --sort by UTF-8 bytes--> shuffle with SplitMix64(run_seed) --> run each:
--     Ctx { seed = sub_seed(run_seed, id), sabotage } -> body(ctx) -> Verdict
--     escaping error / panic becomes Fail("panic") without leaking error text
--     unregistered failure_id at TAP boundary -> "Bail out! invalid failure id"
--   --> TAP v14 on stdout; exit 0 if all passed, 1 on failure/bail/I/O error,
--       2 on unusable CLI arguments.

local io_stderr, io_stdout = io.stderr, io.stdout
local s_byte, s_find, s_format, s_sub = string.byte, string.find, string.format, string.sub
local t_concat, t_sort = table.concat, table.sort
local u_char, u_codes, u_len = utf8.char, utf8.codes, utf8.len
local pcall, rawget, setmetatable, tostring, type = pcall, rawget, setmetatable, tostring, type

local Canon = require("coding_adventures.test_bootstrap.canon")
local Int = require("coding_adventures.test_bootstrap.int")
local Prng = require("coding_adventures.test_bootstrap.prng")
local Verdict = require("coding_adventures.test_bootstrap.verdict")

local Harness = {
  LANE = "lua",
  USAGE_EXIT = 2,
}

local MAX_U64 = Int.sub(Int.pow2(64), 1)

--- True iff `id` is a non-empty ASCII string matching `[A-Za-z0-9._/-]+`.
function Harness.is_valid_test_id(id)
  return type(id) == "string" and #id > 0 and s_find(id, "^[A-Za-z0-9._/%-]+$") ~= nil
end

local function yaml_escape_cp(c)
  if c == 34 then
    return '\\"'
  elseif c == 92 then
    return "\\\\"
  elseif c == 10 then
    return "\\n"
  elseif c == 13 then
    return "\\r"
  elseif c == 9 then
    return "\\t"
  elseif c < 0x20 or c == 0x7F or (c >= 0x80 and c <= 0x9F) or c == 0x2028 or c == 0x2029 or c == 0xFEFF then
    return s_format("\\u%04x", c)
  end
  return u_char(c)
end

--- Formats `text` as a YAML 1.2 double-quoted scalar. Escapes quotes,
-- backslashes, and every control or line-breaking scalar so a message can never
-- close the YAML block early or forge a TAP line.
function Harness.yaml_quote(text)
  local s = tostring(text)
  if not u_len(s) then
    local out = { '"' }
    for i = 1, #s do
      local b = s_byte(s, i)
      if b == 34 then
        out[#out + 1] = '\\"'
      elseif b == 92 then
        out[#out + 1] = "\\\\"
      elseif b == 10 then
        out[#out + 1] = "\\n"
      elseif b == 13 then
        out[#out + 1] = "\\r"
      elseif b == 9 then
        out[#out + 1] = "\\t"
      elseif b < 0x20 or b >= 0x7F then
        out[#out + 1] = s_format("\\u%04x", b)
      else
        out[#out + 1] = s_sub(s, i, i)
      end
    end
    out[#out + 1] = '"'
    return t_concat(out)
  end
  local out = { '"' }
  for _, c in u_codes(s) do
    out[#out + 1] = yaml_escape_cp(c)
  end
  out[#out + 1] = '"'
  return t_concat(out)
end

--- Parses CLI arguments (without program name):
--
--   {}                              -> { seed = 0, sabotage = false }
--   { "--seed", "42" }              -> { seed = 42, sabotage = false }
--   { "--sabotage", "always-pass" } -> { seed = 0, sabotage = true }
--   { "--nocapture" }               -> ignored
--   anything else                   -> nil, error_message (caller exits 2)
function Harness.parse_args(args)
  if args == nil then
    return { seed = 0, sabotage = false }
  end
  if type(args) ~= "table" then
    return nil, "arguments must be a list of strings"
  end
  local seed = 0
  local sabotage = false
  local i = 1
  local n = #args
  while i <= n do
    local a = args[i]
    if a == "--seed" then
      i = i + 1
      if i > n then
        return nil, "--seed needs a value"
      end
      local raw = args[i]
      if type(raw) ~= "string" or not s_find(raw, "^[0-9]+$") then
        return nil, "--seed needs a decimal u64, got " .. Harness.yaml_quote(tostring(raw))
      end
      local ok, parsed = pcall(Int.parse, raw, 20)
      if not ok or Int.cmp(parsed, MAX_U64) > 0 then
        return nil, "--seed " .. Harness.yaml_quote(raw) .. " does not fit in a u64"
      end
      seed = parsed
    elseif a == "--sabotage" then
      i = i + 1
      if i > n or args[i] ~= "always-pass" then
        return nil, "--sabotage needs the mode always-pass"
      end
      sabotage = true
    elseif a == "--nocapture" then
      -- Ignored (build-tool / runner compatibility).
      local _ = a
    else
      return nil, "unknown argument " .. Harness.yaml_quote(tostring(a))
    end
    i = i + 1
  end
  return { seed = seed, sabotage = sabotage }
end

-- ---------------------------------------------------------------------------
-- Ctx: per-test seed and verdict core (with sabotage interposition)
-- ---------------------------------------------------------------------------

local Ctx = {}
Ctx.__index = Ctx
Harness.Ctx = Ctx

function Ctx.new(seed, sabotage)
  return setmetatable({
    seed = seed,
    sabotage = sabotage == true,
  }, Ctx)
end

function Ctx:deep_equal(actual, expected)
  if self.sabotage then
    return Verdict.pass()
  end
  return Verdict.deep_equal(actual, expected)
end

function Ctx:error_is(raised, expected_id)
  if self.sabotage then
    return Verdict.pass()
  end
  return Verdict.error_is(raised, expected_id)
end

-- ---------------------------------------------------------------------------
-- Suite and TAP v14 output
-- ---------------------------------------------------------------------------

local function make_stdout_writer()
  return {
    write = function(_, text)
      return io_stdout:write(text)
    end,
    flush = function()
      return io_stdout:flush()
    end,
  }
end

local function write_raw(writer, text)
  local ok, res, err = pcall(writer.write, writer, text)
  if not ok then
    return nil, res
  end
  if not res then
    return nil, err or "write failed"
  end
  return true
end

local function write_line(writer, line)
  return write_raw(writer, line .. "\n")
end

local function flush_writer(writer)
  if type(writer.flush) ~= "function" then
    return true
  end
  local ok, res, err = pcall(writer.flush, writer)
  if not ok then
    return nil, res
  end
  if res == false then
    return nil, err or "flush failed"
  end
  return true
end

local Suite = {}
Suite.__index = Suite
Harness.Suite = Suite

function Suite.new()
  return setmetatable({
    tests = {},
    id_map = {},
    seen_ids = {},
    problems = {},
  }, Suite)
end

--- Registers a test callback `fn(ctx) -> Verdict`.
-- Invalid or duplicate IDs are recorded and cause the run to `Bail out!`
-- before the TAP plan or any test executes (TF01 section 5.2).
function Suite:add(id, fn)
  if not Harness.is_valid_test_id(id) then
    self.problems[#self.problems + 1] = "invalid test id " .. Harness.yaml_quote(tostring(id))
  elseif self.seen_ids[id] then
    self.problems[#self.problems + 1] = "duplicate test id " .. Harness.yaml_quote(id)
  elseif type(fn) ~= "function" then
    self.problems[#self.problems + 1] = "test body must be a function for " .. Harness.yaml_quote(id)
  else
    self.seen_ids[id] = true
    self.tests[#self.tests + 1] = id
    self.id_map[id] = fn
  end
end

--- Runs the suite in shuffled order, writing TAP v14 to `writer` (default
-- `io.stdout`). Returns `summary, outcomes` on success, or `nil, err` on
-- writer I/O error.
function Suite:run_recorded(options, writer)
  local opts = options or {}
  local seed = rawget(opts, "seed")
  if seed == nil then
    seed = 0
  end
  Int.check(seed, "seed")
  local sabotage = rawget(opts, "sabotage") == true
  local out = writer or make_stdout_writer()

  local ok, err = write_line(out, "TAP version 14")
  if not ok then
    return nil, err
  end
  ok, err = write_line(out, "# tf-lane: " .. Harness.LANE)
  if not ok then
    return nil, err
  end
  ok, err = write_line(out, "# tf-seed: " .. Int.tostring(seed))
  if not ok then
    return nil, err
  end

  local summary = {
    total = #self.tests,
    passed = 0,
    failed = 0,
    bailed = false,
    exit_code = 0,
  }
  local outcomes = {}

  if #self.problems > 0 then
    ok, err = write_line(out, "Bail out! " .. t_concat(self.problems, "; "))
    if not ok then
      return nil, err
    end
    ok, err = flush_writer(out)
    if not ok then
      return nil, err
    end
    summary.bailed = true
    summary.exit_code = 1
    return summary, outcomes
  end

  local sorted_ids = {}
  for i = 1, #self.tests do
    sorted_ids[i] = self.tests[i]
  end
  t_sort(sorted_ids, Canon.byte_less)

  -- Print and flush the plan line before any test runs (TF01 section 6, 8.3).
  ok, err = write_line(out, "1.." .. #sorted_ids)
  if not ok then
    return nil, err
  end
  ok, err = flush_writer(out)
  if not ok then
    return nil, err
  end

  local order = Prng.shuffle_order(seed, sorted_ids)
  for index = 1, #order do
    local id = order[index]
    local body = self.id_map[id]
    local ctx = Ctx.new(Prng.sub_seed(seed, id), sabotage)
    local call_ok, result = pcall(body, ctx)
    local verdict
    if not call_ok then
      -- Never copy a raw panic message into TAP (TF01 section 5.2, VER00 7.3).
      verdict = Verdict.fail("panic", "the test panicked")
    elseif not Verdict.is_verdict(result) then
      verdict = Verdict.fail("panic", "the test did not return a verdict")
    else
      verdict = result
    end

    if rawget(verdict, "status") == "pass" then
      summary.passed = summary.passed + 1
      outcomes[#outcomes + 1] = { id = id, verdict = verdict }
      ok, err = write_line(out, "ok " .. index .. " - " .. id)
      if not ok then
        return nil, err
      end
    else
      local failure_id = rawget(verdict, "failure_id")
      if not Verdict.is_registered_failure_id(failure_id) then
        -- Closed vocabulary check at the TAP serialization boundary (TF01 section 5.3).
        ok, err = write_line(out, "Bail out! invalid failure id")
        if not ok then
          return nil, err
        end
        ok, err = flush_writer(out)
        if not ok then
          return nil, err
        end
        summary.bailed = true
        summary.exit_code = 1
        return summary, outcomes
      end
      summary.failed = summary.failed + 1
      outcomes[#outcomes + 1] = { id = id, verdict = verdict }
      ok, err = write_line(out, "not ok " .. index .. " - " .. id)
      if not ok then
        return nil, err
      end
      ok, err = write_line(out, "  ---")
      if not ok then
        return nil, err
      end
      ok, err = write_line(out, "  failure_id: " .. Harness.yaml_quote(failure_id))
      if not ok then
        return nil, err
      end
      ok, err = write_line(out, "  message: " .. Harness.yaml_quote(rawget(verdict, "message")))
      if not ok then
        return nil, err
      end
      ok, err = write_line(out, "  ...")
      if not ok then
        return nil, err
      end
    end
  end

  ok, err = flush_writer(out)
  if not ok then
    return nil, err
  end
  summary.exit_code = summary.failed == 0 and 0 or 1
  return summary, outcomes
end

function Suite:run(options, writer)
  return (self:run_recorded(options, writer))
end

local function default_cli_args()
  local g_arg = _G.arg
  if type(g_arg) ~= "table" then
    return {}
  end
  local out = {}
  for i = 1, #g_arg do
    out[i] = g_arg[i]
  end
  return out
end

--- CLI entry point: parses `args` (defaults to global `arg[1..#arg]`), runs
-- `suite`, writes TAP v14 to `writer` (default `io.stdout`), and returns the
-- process exit code (0 = all pass, 1 = fail/bail/write error, 2 = bad CLI args).
function Harness.run_main(suite, args, writer, err_writer)
  local cli_args = args
  if cli_args == nil then
    cli_args = default_cli_args()
  end
  local options, parse_err = Harness.parse_args(cli_args)
  if not options then
    local ew = err_writer or io_stderr
    pcall(ew.write, ew, "test-bootstrap: " .. tostring(parse_err) .. "\n")
    pcall(ew.write, ew, "usage: <script> [--seed <u64>] [--sabotage always-pass]\n")
    return Harness.USAGE_EXIT
  end
  local summary = suite:run_recorded(options, writer)
  if not summary then
    return 1
  end
  return summary.exit_code
end

return Harness

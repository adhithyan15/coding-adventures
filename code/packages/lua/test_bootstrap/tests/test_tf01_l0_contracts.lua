-- TF01 Level 0 contracts: verdict core, closed 15-ID vocabulary, deterministic
-- shuffle, TAP v14 runner, bail-outs, YAML escaping, self-corpus, and CLI
-- negative controls (TF01 §§3-6, 8).
package.path = "../src/?.lua;../src/?/init.lua;" .. package.path
local H = require("helper")
local tb = H.tb
local Verdict, Harness, Prng, Tfv, SelfCorpus, FailureIds, Int =
  tb.Verdict, tb.Harness, tb.Prng, tb.Tfv, tb.SelfCorpus, tb.FailureIds, tb.Int
local Value = Tfv.Value

local function make_writer()
  local chunks = {}
  local w = { flushes = 0 }
  function w.write(_, s)
    chunks[#chunks + 1] = s
    return true
  end
  function w.flush(self)
    self.flushes = self.flushes + 1
    return true
  end
  function w.text()
    return table.concat(chunks)
  end
  return w
end

local function lines_of(text)
  local out = {}
  for line in (text .. "\n"):gmatch("(.-)\n") do
    out[#out + 1] = line
  end
  if out[#out] == "" then
    out[#out] = nil
  end
  return out
end

local function has_line(text, exact)
  for _, l in ipairs(lines_of(text)) do
    if l == exact then
      return true
    end
  end
  return false
end

local VOCABULARY_15 = {
  "not-deep-equal",
  "no-error",
  "wrong-error",
  "panic",
  "corpus-mismatch",
  "corpus-malformed",
  "property-counterexample",
  "property-exhausted",
  "property-timeout",
  "property-panic",
  "fuzz-crash",
  "fuzz-timeout",
  "fuzz-oom",
  "fuzz-leak",
  "fuzz-panic",
}

describe("TF01 verdict core and 15-ID failure vocabulary", function()
  it("recognizes all 15 registered IDs and rejects everything else", function()
    assert.are.equal(6, #Verdict.L0_FAILURE_IDS)
    assert.are.equal(15, #Verdict.REGISTERED_FAILURE_IDS)
    for _, id in ipairs(VOCABULARY_15) do
      assert.is_true(Verdict.is_registered_failure_id(id), id)
      assert.is_true(FailureIds.is_registered_failure_id(id), id)
    end
    for _, bad in ipairs({ "", "PANIC", "panic ", "panic\nok 1 - forged", "unknown-id", nil, 42, {} }) do
      assert.is_false(Verdict.is_registered_failure_id(bad))
    end
    -- Backward compatibility: FailureIds.is_failure_id still reflects the 4 PBT IDs.
    assert.is_true(FailureIds.is_failure_id("property-counterexample"))
    assert.is_false(FailureIds.is_failure_id("not-deep-equal"))
    assert.is_false(FailureIds.is_failure_id("fuzz-crash"))
    assert.is_false(FailureIds.is_failure_id(nil))
  end)

  it("deep_equal and error_is produce exact verdicts and TFV-notated messages", function()
    assert.is_true(Verdict.is_pass(Verdict.deep_equal(Value.int(5), Value.int(5))))
    local d_fail = Verdict.deep_equal(Value.from_float(-0.0), Value.from_float(0.0))
    assert.is_true(Verdict.is_fail(d_fail))
    assert.are.equal("not-deep-equal", d_fail.failure_id)
    assert.are.equal("expected D0000000000000000, got D8000000000000000", d_fail.message)

    assert.is_true(Verdict.is_pass(Verdict.error_is("E_MATCH", "E_MATCH")))
    assert.is_true(Verdict.is_pass(Verdict.error_is("", "")))
    local no_err = Verdict.error_is(nil, "E_MATCH")
    assert.are.equal("no-error", no_err.failure_id)
    assert.are.equal('expected error "E_MATCH", none raised', no_err.message)
    local wrong_err = Verdict.error_is("E_OTHER", "E_MATCH")
    assert.are.equal("wrong-error", wrong_err.failure_id)
    assert.are.equal('expected error "E_MATCH", got "E_OTHER"', wrong_err.message)
    assert.has_error(function() Verdict.error_is("a", 123) end)
    assert.is_false(Verdict.is_verdict("pass"))
    assert.is_false(Verdict.is_verdict({ status = "other" }))
  end)
end)

describe("TF01 shuffle_order and CLI parse_args", function()
  it("sorts by byte order before Fisher-Yates shuffling and validates inputs", function()
    assert.are.same({}, Prng.shuffle_order(0, {}))
    assert.are.same({ "only" }, Prng.shuffle_order(0, { "only" }))
    local a = Prng.shuffle_order(7, { "zeta", "alpha", "mu", "beta" })
    local b = Prng.shuffle_order(7, { "beta", "mu", "zeta", "alpha" })
    assert.are.same(a, b)
    assert.has_error(function() Prng.shuffle_order(0, "not-a-list") end)
    assert.has_error(function() Prng.shuffle_order(0, { 123 }) end)
    assert.has_error(function() Prng.shuffle_order(1.5, {}) end)
  end)

  it("parses --seed, --sabotage, --nocapture and rejects bad arguments", function()
    local d = assert(Harness.parse_args(nil))
    assert.are.equal(0, d.seed)
    assert.is_false(d.sabotage)

    local o1 = assert(Harness.parse_args({ "--seed", "007", "--nocapture", "--sabotage", "always-pass" }))
    assert.are.equal(7, o1.seed)
    assert.is_true(o1.sabotage)

    local o2 = assert(Harness.parse_args({ "--seed", "1", "--seed", "18446744073709551615" }))
    assert.are.equal("18446744073709551615", Int.tostring(o2.seed))

    for _, bad in ipairs({
      "bad",
      { "--unknown" },
      { "--seed" },
      { "--seed", "-1" },
      { "--seed", "+1" },
      { "--seed", "18446744073709551616" },
      { "--seed", "abc" },
      { "--sabotage" },
      { "--sabotage", "other" },
    }) do
      local ok, err = Harness.parse_args(bad)
      assert.is_nil(ok)
      assert.is_string(err)
    end
  end)
end)

describe("TF01 Harness Suite, TAP v14, bail-outs, and output safety", function()
  it("runs an empty suite with plan 1..0 and exit 0", function()
    local suite = Harness.Suite.new()
    local w = make_writer()
    local summary, outcomes = suite:run_recorded({ seed = 0 }, w)
    assert.are.equal(0, summary.exit_code)
    assert.are.equal(0, summary.total)
    assert.are.same({}, outcomes)
    assert.are.equal("TAP version 14\n# tf-lane: lua\n# tf-seed: 0\n1..0\n", w.text())
  end)

  it("flushes plan 1..N before running the first test", function()
    local suite = Harness.Suite.new()
    local w = make_writer()
    local saw_plan_before_body = false
    suite:add("first", function()
      saw_plan_before_body = has_line(w.text(), "1..1") and w.flushes >= 1
      return Verdict.pass()
    end)
    local summary = suite:run({ seed = 0 }, w)
    assert.is_true(saw_plan_before_body)
    assert.are.equal(0, summary.exit_code)
  end)

  it("contains panics without leaking error payloads and handles non-verdict returns", function()
    local suite = Harness.Suite.new()
    suite:add("panics/string", function() error("secret-witness-data", 0) end)
    suite:add("panics/table", function() error({ secret = "hidden" }, 0) end)
    suite:add("panics/nil", function() error(nil, 0) end)
    suite:add("panics/forgot", function() return nil end)
    local w = make_writer()
    local summary = suite:run({ seed = 0 }, w)
    assert.are.equal(1, summary.exit_code)
    assert.are.equal(4, summary.failed)
    assert.is_nil(w.text():find("secret", 1, true))
    assert.is_nil(w.text():find("hidden", 1, true))
    assert.is_truthy(w.text():find('failure_id: "panic"', 1, true))
  end)

  it("bails out before running tests on invalid or duplicate test IDs", function()
    local ran = false
    local s1 = Harness.Suite.new()
    s1:add("valid/ok", function()
      ran = true
      return Verdict.pass()
    end)
    s1:add("bad id!", function()
      ran = true
      return Verdict.pass()
    end)
    local w1 = make_writer()
    local sum1 = s1:run({ seed = 0 }, w1)
    assert.is_false(ran)
    assert.is_true(sum1.bailed)
    assert.are.equal(1, sum1.exit_code)
    assert.is_truthy(w1.text():find("Bail out!", 1, true))
    assert.is_nil(w1.text():find("1..", 1, true))

    local s2 = Harness.Suite.new()
    s2:add("dup", function() return Verdict.pass() end)
    s2:add("dup", function() return Verdict.pass() end)
    local w2 = make_writer()
    local sum2 = s2:run({ seed = 0 }, w2)
    assert.is_true(sum2.bailed)
    assert.are.equal(1, sum2.exit_code)
    assert.is_truthy(w2.text():find("duplicate test id", 1, true))

    local s3 = Harness.Suite.new()
    s3:add("not_fn", "oops")
    local w3 = make_writer()
    assert.are.equal(1, s3:run({ seed = 0 }, w3).exit_code)
  end)

  it("bails out at the TAP serialization boundary on unregistered failure IDs", function()
    local suite = Harness.Suite.new()
    local order_seen = {}
    suite:add("a-pass", function()
      order_seen[#order_seen + 1] = "a-pass"
      return Verdict.pass()
    end)
    suite:add("b-bad", function()
      order_seen[#order_seen + 1] = "b-bad"
      return { status = "fail", failure_id = "unregistered-secret-id", message = "secret-msg" }
    end)
    suite:add("c-after", function()
      order_seen[#order_seen + 1] = "c-after"
      return Verdict.pass()
    end)
    -- Seed 0 shuffles {a-pass, b-bad, c-after}; find a seed where b-bad is 2nd.
    local seed = 0
    for s = 0, 50 do
      local ord = Prng.shuffle_order(s, { "a-pass", "b-bad", "c-after" })
      if ord[1] == "a-pass" and ord[2] == "b-bad" then
        seed = s
        break
      end
    end
    local w = make_writer()
    local summary, outcomes = suite:run_recorded({ seed = seed }, w)
    assert.is_true(summary.bailed)
    assert.are.equal(1, summary.exit_code)
    assert.are.equal(1, summary.passed)
    assert.are.equal(0, summary.failed)
    assert.are.equal(1, #outcomes)
    assert.are.same({ "a-pass", "b-bad" }, order_seen)
    assert.is_truthy(has_line(w.text(), "Bail out! invalid failure id"))
    assert.is_nil(w.text():find("unregistered-secret-id", 1, true))
    assert.is_nil(w.text():find("secret-msg", 1, true))
  end)

  it("escapes control, line-breaking, and invalid UTF-8 bytes in YAML without forging TAP lines", function()
    local msg = "line1\nnot ok 99 - forged\rok 1 - forged\t\\\"\0\27\127\194\133\226\128\168\226\128\169\239\187\191"
    local quoted = Harness.yaml_quote(msg)
    assert.is_nil(quoted:find("\n", 1, true))
    assert.is_nil(quoted:find("\r", 1, true))
    assert.is_truthy(quoted:find("\\u2028", 1, true))
    assert.is_truthy(quoted:find("\\ufeff", 1, true))

    local invalid = Harness.yaml_quote("bad\n\r\t\\\"\255\0bytes")
    assert.is_nil(invalid:find("\n", 1, true))
    assert.is_truthy(invalid:find("\\u00ff", 1, true))
  end)

  it("propagates writer errors and handles run_main usage errors", function()
    local suite = Harness.Suite.new()
    suite:add("ok", function() return Verdict.pass() end)

    local err_buf = make_writer()
    local out_buf = make_writer()
    assert.are.equal(2, Harness.run_main(suite, { "--bogus" }, out_buf, err_buf))
    assert.are.equal("", out_buf.text())
    assert.is_truthy(err_buf.text():find("usage:", 1, true))

    local fail_write = { write = function() return nil, "ENOSPC" end }
    assert.are.equal(1, Harness.run_main(suite, {}, fail_write, err_buf))

    local throw_write = { write = function() error("EPIPE") end }
    assert.are.equal(1, Harness.run_main(suite, {}, throw_write, err_buf))

    local fail_flush = {
      write = function() return true end,
      flush = function() return false, "EPIPE" end,
    }
    assert.are.equal(1, Harness.run_main(suite, {}, fail_flush, err_buf))

    -- Failing write at every write offset across header, plan, ok, not ok, YAML, and bail-out.
    local mixed = Harness.Suite.new()
    mixed:add("a-ok", function() return Verdict.pass() end)
    mixed:add("b-fail", function() return Verdict.fail("not-deep-equal", "x") end)
    for fail_at = 1, 10 do
      local count = 0
      local w_at = {
        write = function()
          count = count + 1
          if count == fail_at then
            return nil, "EPIPE"
          end
          return true
        end,
        flush = function() return true end,
      }
      assert.is_nil((mixed:run({ seed = 0 }, w_at)))
    end

    -- Failing flush after plan 1..N, and throwing flush.
    assert.is_nil((suite:run({ seed = 0 }, {
      write = function() return true end,
      flush = function() return false end,
    })))
    assert.is_nil((suite:run({ seed = 0 }, {
      write = function() return true end,
      flush = function() error("boom") end,
    })))

    -- Default arg lookup when args == nil (runs empty suite into out_buf).
    local empty = Harness.Suite.new()
    local empty_out = make_writer()
    local saved_arg = _G.arg
    _G.arg = { "--seed", "0" }
    local ok, code_or_err = pcall(Harness.run_main, empty, nil, empty_out, err_buf)
    _G.arg = saved_arg
    assert.is_true(ok, tostring(code_or_err))
    assert.are.equal(0, code_or_err)
    assert.is_truthy(has_line(empty_out.text(), "1..0"))

    local bad_id_suite = Harness.Suite.new()
    bad_id_suite:add("bad id", function() return Verdict.pass() end)
    local fail_flush_w = { write = function() return true end, flush = function() return false end }
    assert.is_nil((bad_id_suite:run({ seed = 0 }, fail_flush_w)))
    assert.is_nil((bad_id_suite:run({ seed = 0 }, {
      write = function(_, s)
        if s:find("Bail out!", 1, true) then return nil, "EPIPE" end
        return true
      end,
    })))

    local bad_fid_suite = Harness.Suite.new()
    bad_fid_suite:add("bad-fid", function() return Verdict.fail("unknown", "x") end)
    assert.is_nil((bad_fid_suite:run({ seed = 0 }, {
      write = function(_, s)
        if s:find("Bail out!", 1, true) then return nil, "EPIPE" end
        return true
      end,
    })))
    assert.is_nil((bad_fid_suite:run({ seed = 0 }, {
      write = function() return true end,
      flush = function()
        -- First flush is after 1..1; fail second flush on Bail out!
        bad_fid_suite._fl = (bad_fid_suite._fl or 0) + 1
        return bad_fid_suite._fl < 2
      end,
    })))

    -- Failing flush after final test line.
    local fl2 = 0
    assert.is_nil((suite:run({ seed = 0 }, {
      write = function() return true end,
      flush = function() fl2 = fl2 + 1; return fl2 < 2 end,
    })))
  end)
end)

describe("TF01 self-corpus (85 cases), sabotage contract, and CLI", function()
  local tfv_text = H.read_file(H.repo_root() .. "/code/specs/fixtures/test-bootstrap-v1/cases.tfv")
  local parsed_records = assert(Tfv.parse_file(tfv_text))

  it("evaluates all 85 test-bootstrap-v1 cases cleanly", function()
    assert.are.equal(85, #parsed_records)
    local w = make_writer()
    local summary, outcomes, count = SelfCorpus.evaluate_tfv(tfv_text, { seed = 0 }, w)
    assert.are.equal(85, count)
    assert.are.equal(0, summary.exit_code)
    assert.are.equal(85, summary.passed)
    assert.are.equal(0, summary.failed)
    assert.are.equal(85, #outcomes)
  end)

  it("in --sabotage always-pass mode, fails on exactly the corpus fail deep_equal/error_is records", function()
    local expected_fails = {}
    for _, rec in ipairs(parsed_records) do
      local op = Tfv.as_text(Tfv.record_field(rec, "op"))
      if op == "deep_equal" or op == "error_is" then
        if Tfv.as_text(Tfv.record_field(rec, "verdict")) == "fail" then
          expected_fails[rec.id] = true
        end
      end
    end

    local w = make_writer()
    local summary, outcomes = SelfCorpus.evaluate_tfv(tfv_text, { seed = 0, sabotage = true }, w)
    assert.are.equal(1, summary.exit_code)
    local actual_fails = {}
    for _, o in ipairs(outcomes) do
      if o.verdict.status == "fail" then
        assert.are.equal("corpus-mismatch", o.verdict.failure_id)
        actual_fails[o.id] = true
      end
    end
    assert.are.same(expected_fails, actual_fails)
  end)

  it("detects corruptions across every self-corpus op and malformed records", function()
    local ctx = Harness.Ctx.new(0, false)
    local function rec(id, fields)
      return { id = id, fields = {}, field_map = fields }
    end
    local bad_records = {
      rec("c/de", {
        op = Value.text("deep_equal"),
        actual = Value.int(1),
        expected = Value.int(1),
        verdict = Value.text("fail"),
        failure_id = Value.text("not-deep-equal"),
      }),
      rec("c/ei", {
        op = Value.text("error_is"),
        raised = Value.null(),
        expected = Value.text("A"),
        verdict = Value.text("pass"),
      }),
      rec("c/fid", {
        op = Value.text("failure_id_valid"),
        input = Value.text("panic"),
        valid = Value.bool(false),
      }),
      rec("c/sm", {
        op = Value.text("splitmix64"),
        seed = Value.int(0),
        outputs = Value.list({ Value.int(1) }),
      }),
      rec("c/fnv", {
        op = Value.text("fnv1a64"),
        input = Value.bytes(""),
        hash = Value.int(0),
      }),
      rec("c/shuf", {
        op = Value.text("shuffle"),
        seed = Value.int(0),
        ids = Value.list({ Value.text("a"), Value.text("b") }),
        order = Value.list({ Value.text("x"), Value.text("y") }),
      }),
      rec("c/shuf2", {
        op = Value.text("shuffle"),
        seed = Value.int(0),
        ids = Value.list({ Value.text("a") }),
        order = Value.list({}),
      }),
      rec("c/sub", {
        op = Value.text("sub_seed"),
        seed = Value.int(0),
        test_id = Value.text("a"),
        sub_seed = Value.int(0),
      }),
      rec("c/rej", {
        op = Value.text("tfv_reject"),
        text = Value.text("tfv 1\nr R0\n"),
      }),
    }
    for _, r in ipairs(bad_records) do
      local v = SelfCorpus.check_record(ctx, r)
      assert.are.equal("corpus-mismatch", v.failure_id, r.id)
    end

    local malformed = {
      rec("m/missing", { op = Value.text("deep_equal") }),
      rec("m/unknown-op", { op = Value.text("teleport") }),
      rec("m/bad-raised", {
        op = Value.text("error_is"),
        raised = Value.int(1),
        expected = Value.text("A"),
        verdict = Value.text("pass"),
      }),
      rec("m/bad-valid", {
        op = Value.text("failure_id_valid"),
        input = Value.text("panic"),
        valid = Value.int(1),
      }),
      rec("m/bad-verdict", {
        op = Value.text("deep_equal"),
        actual = Value.int(1),
        expected = Value.int(1),
        verdict = Value.text("maybe"),
      }),
      rec("m/bad-u64", {
        op = Value.text("splitmix64"),
        seed = Value.int(-1),
        outputs = Value.list({}),
      }),
      rec("m/bad-list", {
        op = Value.text("splitmix64"),
        seed = Value.int(0),
        outputs = Value.int(1),
      }),
      rec("m/bad-u64-item", {
        op = Value.text("splitmix64"),
        seed = Value.int(0),
        outputs = Value.list({ Value.text("x") }),
      }),
      rec("m/bad-text-item", {
        op = Value.text("shuffle"),
        seed = Value.int(0),
        ids = Value.list({ Value.int(1) }),
        order = Value.list({}),
      }),
      rec("m/bad-bytes", {
        op = Value.text("fnv1a64"),
        input = Value.text("a"),
        hash = Value.int(0),
      }),
    }
    for _, r in ipairs(malformed) do
      local suite = SelfCorpus.build_suite({ r })
      local w = make_writer()
      local sum = suite:run({ seed = 0 }, w)
      assert.are.equal(1, sum.exit_code)
      assert.is_truthy(w.text():find('failure_id: "corpus-malformed"', 1, true), r.id)
    end
  end)

  it("executes standalone bin/self_corpus_runner.lua for normal (0), sabotage (1), and bad args (2)", function()
    local is_windows = package.config:sub(1, 1) == "\\"
    local function active_lua_exe()
      local k = 0
      while type(arg) == "table" and arg[k - 1] ~= nil do
        k = k - 1
      end
      if k < 0 and type(arg[k]) == "string" and arg[k] ~= "" then
        local exe = arg[k]
        if is_windows and exe == "lua" then
          return "lua.exe"
        end
        return exe
      end
      local env_exe = os.getenv("LUA_EXE")
      if env_exe and env_exe ~= "" then
        return env_exe
      end
      if is_windows then
        local appdata = os.getenv("APPDATA")
        if appdata and appdata ~= "" then
          local lr_lua = appdata .. "\\luarocks\\bin\\lua.exe"
          local f = io.open(lr_lua, "rb")
          if f then
            f:close()
            return lr_lua
          end
        end
        return "lua.exe"
      end
      return "lua"
    end

    local function quote_arg(s)
      if is_windows then
        return '"' .. s:gsub("/", "\\") .. '"'
      end
      return "'" .. s:gsub("'", "'\\''") .. "'"
    end

    local function run_cli(cli_args)
      local stdout_path = os.tmpname()
      local stderr_path = os.tmpname()
      local exe = active_lua_exe()
      local parts = { quote_arg(exe), quote_arg("../bin/self_corpus_runner.lua") }
      for _, a in ipairs(cli_args) do
        parts[#parts + 1] = quote_arg(a)
      end
      local redir = " > " .. quote_arg(stdout_path) .. " 2> " .. quote_arg(stderr_path)
      local cmd = table.concat(parts, " ") .. redir
      if is_windows then
        cmd = 'cmd.exe /d /s /c "' .. cmd .. '"'
      end
      local ok, _, code = os.execute(cmd)
      local exit_code = type(ok) == "number" and ok or (ok == true and 0 or code)
      local out_data = H.read_file(stdout_path):gsub("\r\n", "\n")
      local err_data = H.read_file(stderr_path):gsub("\r\n", "\n")
      os.remove(stdout_path)
      os.remove(stderr_path)
      return exit_code, out_data, err_data
    end

    local code0, out0 = run_cli({})
    assert.are.equal(0, code0)
    assert.is_truthy(has_line(out0, "1..85"))

    local code1, out1 = run_cli({ "--sabotage", "always-pass" })
    assert.are.equal(1, code1)
    assert.is_truthy(has_line(out1, "1..85"))
    assert.is_truthy(out1:find("\nnot ok ", 1, true))

    local code2, out2, err2 = run_cli({ "--bogus" })
    assert.are.equal(2, code2)
    assert.are.equal("", out2)
    assert.is_truthy(err2:find("usage:", 1, true))
  end)
end)

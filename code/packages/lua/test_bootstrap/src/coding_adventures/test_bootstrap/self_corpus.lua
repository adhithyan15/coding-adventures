--- Pure evaluator for the shared TF01 self-corpus (`test-bootstrap-v1/cases.tfv`,
-- TF01 section 4).
--
-- Performs zero file I/O: callers pass the parsed records or raw TFV document
-- text. Every record becomes one test inside `Harness.Suite`, using `Ctx` for
-- `deep_equal` and `error_is` so `--sabotage always-pass` exercises the real
-- failure reporting path.

local error, ipairs, pcall, rawget, type = error, ipairs, pcall, rawget, type

local Harness = require("coding_adventures.test_bootstrap.harness")
local Int = require("coding_adventures.test_bootstrap.int")
local Prng = require("coding_adventures.test_bootstrap.prng")
local Tfv = require("coding_adventures.test_bootstrap.tfv")
local Verdict = require("coding_adventures.test_bootstrap.verdict")

local SelfCorpus = {}

local MALFORMED = {}

local function malformed(msg)
  error({ [MALFORMED] = true, message = msg }, 0)
end

local function field(record, name)
  local val = Tfv.record_field(record, name)
  if val == nil then
    malformed("missing field " .. name)
  end
  return val
end

local function field_text(record, name)
  local s = Tfv.as_text(field(record, name))
  if s == nil then
    malformed(name .. " must be text")
  end
  return s
end

local function field_u64(record, name)
  local n = Tfv.as_u64(field(record, name))
  if n == nil then
    malformed(name .. " must be a u64")
  end
  return n
end

local function field_list(record, name)
  local items = Tfv.as_list(field(record, name))
  if items == nil then
    malformed(name .. " must be a list")
  end
  return items
end

local function list_u64s(items, name)
  local out = {}
  for i = 1, #items do
    local n = Tfv.as_u64(items[i])
    if n == nil then
      malformed(name .. "[" .. i .. "] must be a u64")
    end
    out[i] = n
  end
  return out
end

local function list_texts(items, name)
  local out = {}
  for i = 1, #items do
    local s = Tfv.as_text(items[i])
    if s == nil then
      malformed(name .. "[" .. i .. "] must be text")
    end
    out[i] = s
  end
  return out
end

local function agree(ok, detail)
  if ok then
    return Verdict.pass()
  end
  return Verdict.fail("corpus-mismatch", "disagrees with the corpus: " .. detail)
end

local function expect_verdict(record, got)
  local want = field_text(record, "verdict")
  local matches = false
  if want == "pass" then
    matches = rawget(got, "status") == "pass"
  elseif want == "fail" then
    local want_id = field_text(record, "failure_id")
    matches = rawget(got, "status") == "fail" and rawget(got, "failure_id") == want_id
  else
    malformed("verdict must be pass or fail, got " .. want)
  end
  if matches then
    return Verdict.pass()
  end
  local said = rawget(got, "status") == "pass" and "pass" or ("fail (" .. tostring(rawget(got, "failure_id")) .. ")")
  return Verdict.fail("corpus-mismatch", "disagrees with the corpus: expects " .. want .. ", core said " .. said)
end

--- Evaluates a single `test-bootstrap-v1` TFV record through `ctx`.
-- Raises a `MALFORMED` sentinel (caught by `build_suite` -> `corpus-malformed`)
-- if required fields are missing or have the wrong TFV kind.
function SelfCorpus.check_record(ctx, record)
  local op = field_text(record, "op")
  if op == "deep_equal" then
    local got = ctx:deep_equal(field(record, "actual"), field(record, "expected"))
    return expect_verdict(record, got)
  elseif op == "error_is" then
    local raised_val = field(record, "raised")
    local raised
    if rawget(raised_val, "kind") == "null" then
      raised = nil
    else
      raised = Tfv.as_text(raised_val)
      if raised == nil then
        malformed("raised must be null or text")
      end
    end
    local got = ctx:error_is(raised, field_text(record, "expected"))
    return expect_verdict(record, got)
  elseif op == "failure_id_valid" then
    local input = field_text(record, "input")
    local valid_val = field(record, "valid")
    if rawget(valid_val, "kind") ~= "bool" then
      malformed("valid must be bool")
    end
    local got = Verdict.is_registered_failure_id(input)
    return agree(got == rawget(valid_val, "value"), "failure-ID membership disagrees for " .. input)
  elseif op == "splitmix64" then
    local rng = Prng.new(field_u64(record, "seed"))
    local want = list_u64s(field_list(record, "outputs"), "outputs")
    for i = 1, #want do
      local got = rng:next_u64()
      if not Int.eq(got, want[i]) then
        return Verdict.fail(
          "corpus-mismatch",
          "splitmix64 output #" .. i .. " mismatch: got " .. Int.tostring(got) .. ", want " .. Int.tostring(want[i])
        )
      end
    end
    return Verdict.pass()
  elseif op == "fnv1a64" then
    local input = Tfv.as_bytes(field(record, "input"))
    if input == nil then
      malformed("input must be bytes")
    end
    local got = Prng.fnv1a64(input)
    local want = field_u64(record, "hash")
    return agree(Int.eq(got, want), "fnv1a64 got " .. Int.tostring(got) .. ", want " .. Int.tostring(want))
  elseif op == "shuffle" then
    local seed = field_u64(record, "seed")
    local ids = list_texts(field_list(record, "ids"), "ids")
    local want = list_texts(field_list(record, "order"), "order")
    local got = Prng.shuffle_order(seed, ids)
    if #got ~= #want then
      return Verdict.fail("corpus-mismatch", "shuffle length mismatch")
    end
    for i = 1, #want do
      if got[i] ~= want[i] then
        return Verdict.fail("corpus-mismatch", "shuffle order mismatch at index " .. i)
      end
    end
    return Verdict.pass()
  elseif op == "sub_seed" then
    local got = Prng.sub_seed(field_u64(record, "seed"), field_text(record, "test_id"))
    local want = field_u64(record, "sub_seed")
    return agree(Int.eq(got, want), "sub_seed got " .. Int.tostring(got) .. ", want " .. Int.tostring(want))
  elseif op == "tfv_reject" then
    local parsed, _ = Tfv.parse_file(field_text(record, "text"))
    if parsed == nil then
      return Verdict.pass()
    end
    return Verdict.fail("corpus-mismatch", "the parser accepted a text it must reject")
  end
  malformed("unknown op " .. op)
end

--- Builds a `Harness.Suite` containing one test per parsed TFV record.
function SelfCorpus.build_suite(records)
  local suite = Harness.Suite.new()
  for _, record in ipairs(records) do
    suite:add(record.id, function(ctx)
      local ok, res = pcall(SelfCorpus.check_record, ctx, record)
      if ok then
        return res
      end
      if type(res) == "table" and rawget(res, MALFORMED) then
        return Verdict.fail("corpus-malformed", rawget(res, "message"))
      end
      error(res, 0)
    end)
  end
  return suite
end

--- Parses `tfv_text`, builds the suite, and runs it with `options` and `writer`.
function SelfCorpus.evaluate_tfv(tfv_text, options, writer)
  local records, err = Tfv.parse_file(tfv_text)
  if not records then
    return nil, err
  end
  local suite = SelfCorpus.build_suite(records)
  local summary, outcomes = suite:run_recorded(options, writer)
  return summary, outcomes, #records
end

return SelfCorpus
